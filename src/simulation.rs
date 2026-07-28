//! 演化状态与主演化循环。
//!
//! 每 tick 的流程：
//! 1. 生成新任务输入（每 TASK_CHECK_INTERVAL tick）
//! 2. 遍历全体有机体，执行 BASE + 累积奖励 条指令
//! 3. 处理解题事件（正确 → 奖励 CPU 周期池）
//! 4. 处理分裂事件（繁殖 + 突变 + 空间竞争）
//! 5. 定期淘汰无繁殖能力的老个体
//! 6. 定期输出统计 + 自动快照
//!
//! 主循环单线程运行，零 I/O 阻塞。日志和快照走后台线程。

use crate::config;
use crate::cpu::{step, CpuEvent};
use crate::genome;
use crate::organism::{Organism, OrganismId};
use crate::population::Population;
use crate::task::TaskSuite;
use crate::types::Instruction;
use crate::world::{Pos, World};
use rand::Rng;
use rand::SeedableRng;
use rand_xoshiro::Xoshiro256PlusPlus;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;

// ═══════════════════════════════════════════════════════════════════
// 通道消息类型
// ═══════════════════════════════════════════════════════════════════

#[derive(Debug, Clone)]
pub struct SimulationStats {
    pub tick: u64,
    pub avg_generation: f64,
    pub max_generation: u64,
    pub population: usize,
    pub avg_tasks: f64,
    pub max_tasks: u64,
    pub avg_bonus_pool: f64,
    pub total_born: u64,
    pub total_died: u64,
    pub births_this_tick: u64,
    pub deaths_this_tick: u64,
    pub tasks_completed_this_tick: u64,
    pub avg_genome_length: f64,
    pub avg_age: f64,
    pub total_divisions: u64,
    pub total_tasks_completed: u64,
    #[allow(dead_code)]
    pub occupied_cells: usize,
    pub ticks_per_sec: f64,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum LogCommand {
    Stats(SimulationStats),
    Event(String),
    Shutdown,
}

#[derive(Debug, Clone)]
pub enum SnapshotCommand {
    Save {
        tick: u64,
        rng_seed: u64,
        total_born: u64,
        total_died: u64,
        genome_data: Vec<(usize, Vec<u8>)>,
        positions: Vec<(usize, usize, usize)>,
    },
    Shutdown,
}

// ═══════════════════════════════════════════════════════════════════
// 演化模拟器
// ═══════════════════════════════════════════════════════════════════

pub struct Simulation {
    pub population: Population,
    pub world: World,
    pub task_suite: TaskSuite,
    pub rng: Xoshiro256PlusPlus,
    pub tick: u64,
    pub log_tx: mpsc::SyncSender<LogCommand>,
    pub snapshot_tx: mpsc::SyncSender<SnapshotCommand>,
    pub running: Arc<AtomicBool>,
    last_console_print_tick: u64,
    pub last_snapshot_tick: u64,
    pub start_time: std::time::Instant,
    births_this_tick: u64,
    deaths_this_tick: u64,
    tasks_completed_this_tick: u64,
}

impl Simulation {
    pub fn new(
        log_tx: mpsc::SyncSender<LogCommand>,
        snapshot_tx: mpsc::SyncSender<SnapshotCommand>,
        running: Arc<AtomicBool>,
        seed: Option<u64>,
    ) -> Self {
        let seed = seed.unwrap_or(0xDEADBEEF_CAFE_BABE);
        let rng = Xoshiro256PlusPlus::seed_from_u64(seed);

        let mut sim = Simulation {
            population: Population::with_capacity(config::WORLD_SIZE),
            world: World::new(),
            task_suite: TaskSuite::new(),
            rng,
            tick: 0,
            log_tx,
            snapshot_tx,
            running,
            last_console_print_tick: 0,
            last_snapshot_tick: 0,
            start_time: std::time::Instant::now(),
            births_this_tick: 0,
            deaths_this_tick: 0,
            tasks_completed_this_tick: 0,
        };

        sim.seed_world();
        sim
    }

    fn seed_world(&mut self) {
        for _ in 0..config::INITIAL_POPULATION {
            let genome = genome::random_genome(config::INITIAL_GENOME_LENGTH, &mut self.rng);
            let org = Organism::new(
                OrganismId(0),
                OrganismId(0),
                genome,
                0,
                1, // 始祖世代 = 1
            );
            let id = self.population.insert(org);
            let pos = self
                .world
                .random_empty_pos(self.rng.gen_range(0..config::WORLD_SIZE));
            if let Some(pos) = pos {
                self.world.place(pos, id);
            } else {
                let pos = Pos::new(
                    self.rng.gen_range(0..config::WORLD_WIDTH),
                    self.rng.gen_range(0..config::WORLD_HEIGHT),
                );
                if let Some(old_id) = self.world.place(pos, id) {
                    self.population.kill(old_id);
                }
            }
        }
    }

    // ── 主演化循环 ──────────────────────────────────────────────

    pub fn run(&mut self) {
        while self.running.load(Ordering::Relaxed) {
            self.tick = self.tick.wrapping_add(1);

            self.births_this_tick = 0;
            self.deaths_this_tick = 0;
            self.tasks_completed_this_tick = 0;

            // ── Phase 1: 刷新任务输入 ──
            if self.tick % config::TASK_CHECK_INTERVAL == 0 {
                self.task_suite.generate_inputs(&mut self.rng);
            }

            // ── Phase 2: 快照存活 ID ──
            let alive_ids: Vec<OrganismId> = self.population.alive_ids();
            let mut divide_events: Vec<(OrganismId, Vec<Instruction>)> = Vec::new();
            let mut task_events: Vec<OrganismId> = Vec::new();

            // ── Phase 3: 执行每个有机体 ──
            // ★ 关键：解题 → 奖励周期池 → 更多 CPU 时间 → 更多繁殖机会
            // 这是 Avida 选择压力的核心反馈回路。
            for &org_id in &alive_ids {
                let org = match self.population.get_mut(org_id) {
                    Some(o) => o,
                    None => continue,
                };

                org.age_ticks += 1;

                // 计算本 tick 可用周期 =
                //   基础周期 + 消耗奖励池（最多一次消费上限）
                let bonus_spend = org.bonus_pool.min(config::MAX_BONUS_PER_TICK);
                org.bonus_pool = org.bonus_pool.saturating_sub(bonus_spend);
                let cycles = config::BASE_CYCLES_PER_TICK + bonus_spend;

                for _ in 0..cycles {
                    let g_len = org.genome.len();
                    if g_len == 0 {
                        break;
                    }
                    let event = {
                        let cpu = &mut org.cpu;
                        let genome = &org.genome;
                        step(cpu, genome)
                    };
                    org.total_instructions_executed += 1;

                    match event {
                        CpuEvent::None => {}
                        CpuEvent::Divide(child_genome) => {
                            divide_events.push((org_id, child_genome));
                            break;
                        }
                        CpuEvent::TaskCompleted => {
                            task_events.push(org_id);
                        }
                    }
                }
            }

            // ── Phase 4: 任务完成 → 奖励周期 ──
            for org_id in &task_events {
                if let Some(org) = self.population.get_mut(*org_id) {
                    let task = self.task_suite.get_task(org.current_task_index);
                    if self.task_suite.check(task, org.cpu.task_output) {
                        org.tasks_completed += 1;
                        org.task_solved_this_cycle = true;
                        self.tasks_completed_this_tick += 1;
                        // ★ 解题奖励：注入 bonus 周期池，上限封顶
                        org.bonus_pool = org
                            .bonus_pool
                            .saturating_add(config::TASK_BONUS_CYCLES)
                            .min(config::MAX_BONUS_CYCLES);
                    }
                    org.current_task_index =
                        (org.current_task_index + 1) % self.task_suite.task_count();
                    org.cpu.set_task_inputs(
                        self.task_suite.current_a,
                        self.task_suite.current_b,
                    );
                }
            }

            // ── Phase 5: 繁殖 ──
            let n_div = divide_events.len();
            if n_div > 1 {
                for i in 0..n_div {
                    let j = self.rng.gen_range(0..n_div);
                    divide_events.swap(i, j);
                }
            }

            for (parent_id, child_genome_template) in &divide_events {
                let parent_pos = match self.world.position_of(*parent_id) {
                    Some(p) => p,
                    None => continue,
                };

                let child_genome = genome::mutate_copy(child_genome_template, &mut self.rng);

                let parent = match self.population.get(*parent_id) {
                    Some(p) => p,
                    None => continue,
                };
                let parent_gen = parent.generation;
                let mutation_count = if child_genome.len() != child_genome_template.len() {
                    1u64
                } else {
                    child_genome_template
                        .iter()
                        .zip(child_genome.iter())
                        .filter(|(a, b)| a != b)
                        .count() as u64
                };

                let child = Organism::new(
                    OrganismId(0),
                    *parent_id,
                    child_genome,
                    self.tick,
                    parent_gen + 1,
                );

                let placed = if let Some(empty_pos) = self.world.find_empty_neighbor(parent_pos) {
                    let child_id = self.population.insert(child);
                    self.world.place(empty_pos, child_id);
                    self.births_this_tick += 1;
                    if let Some(c) = self.population.get_mut(child_id) {
                        c.mutations_at_birth = mutation_count;
                    }
                    true
                } else {
                    let neighbors = self.world.neighbors(parent_pos);
                    let idx = self.rng.gen_range(0..neighbors.len());
                    let target_pos = neighbors[idx];

                    if let Some(existing_id) = self.world.get(target_pos) {
                        let should_replace = match self.population.get(existing_id) {
                            Some(existing) => {
                                existing.age_ticks > config::MIN_NEIGHBOR_AGE_FOR_REPLACE
                            }
                            None => true,
                        };
                        if should_replace {
                            self.world.remove(existing_id);
                            self.population.kill(existing_id);
                            self.deaths_this_tick += 1;
                            let child_id = self.population.insert(child);
                            self.world.place(target_pos, child_id);
                            self.births_this_tick += 1;
                            if let Some(c) = self.population.get_mut(child_id) {
                                c.mutations_at_birth = mutation_count;
                            }
                            true
                        } else {
                            false
                        }
                    } else {
                        let child_id = self.population.insert(child);
                        self.world.place(target_pos, child_id);
                        self.births_this_tick += 1;
                        if let Some(c) = self.population.get_mut(child_id) {
                            c.mutations_at_birth = mutation_count;
                        }
                        true
                    }
                };
                let _ = placed; // 未成功放置的子代直接丢弃

                if let Some(p) = self.population.get_mut(*parent_id) {
                    p.divide_count += 1;
                }
            }

            // ── Phase 6: 定期淘汰 ──
            if self.tick % 1000 == 0 {
                let culled = self.population.cull_old(self.tick, 5000);
                self.deaths_this_tick += culled as u64;
            }

            // ── Phase 7: 控制台统计输出 ──
            if self.tick - self.last_console_print_tick >= config::HEADLESS_STATS_INTERVAL_TICKS {
                self.last_console_print_tick = self.tick;
                let s = self.gather_stats();
                // 发送到日志线程
                let _ = self.log_tx.try_send(LogCommand::Stats(s.clone()));
                // 控制台输出
                eprintln!(
                    "[{}]  UD:{:>10}  GEN:{:>5.1}/{:>4}  FIT:{:>5.1}/{:>4}  ORG:{:>4}  奖励池均值:{:>5.0}  TPS:{:>7.0}  出生:{:>7}  死亡:{:>7}",
                    humantime(self.start_time.elapsed().as_secs()),
                    s.tick,
                    s.avg_generation,
                    s.max_generation,
                    s.avg_tasks,
                    s.max_tasks,
                    s.population,
                    s.avg_bonus_pool,
                    s.ticks_per_sec,
                    s.total_born,
                    s.total_died,
                );
            }

            // ── Phase 8: 自动快照 ──
            if self.tick - self.last_snapshot_tick >= config::SNAPSHOT_INTERVAL_TICKS {
                self.last_snapshot_tick = self.tick;
                let snap_cmd = self.build_snapshot_command();
                let _ = self.snapshot_tx.try_send(snap_cmd);
            }
        }
    }

    // ── 统计 ────────────────────────────────────────────────────

    pub fn gather_stats(&self) -> SimulationStats {
        let mut total_genome_len = 0usize;
        let mut total_age = 0u64;
        let mut total_div = 0u64;
        let mut total_tasks = 0u64;
        let mut total_gen = 0u64;
        let mut max_gen = 0u64;
        let mut max_tasks = 0u64;
        let mut total_bonus = 0u64;
        let count = self.population.alive_count();

        for org in self.population.iter_alive() {
            total_genome_len += org.genome_len();
            total_age += org.age_ticks;
            total_div += org.divide_count;
            total_tasks += org.tasks_completed;
            total_gen += org.generation;
            total_bonus += org.bonus_pool as u64;
            if org.generation > max_gen { max_gen = org.generation; }
            if org.tasks_completed > max_tasks { max_tasks = org.tasks_completed; }
        }

        let elapsed = self.start_time.elapsed().as_secs_f64();
        let ticks_per_sec = if elapsed > 0.0 { self.tick as f64 / elapsed } else { 0.0 };

        SimulationStats {
            tick: self.tick,
            avg_generation: if count > 0 { total_gen as f64 / count as f64 } else { 0.0 },
            max_generation: max_gen,
            population: count,
            avg_tasks: if count > 0 { total_tasks as f64 / count as f64 } else { 0.0 },
            max_tasks,
            avg_bonus_pool: if count > 0 { total_bonus as f64 / count as f64 } else { 0.0 },
            total_born: self.population.total_born,
            total_died: self.population.total_died,
            births_this_tick: self.births_this_tick,
            deaths_this_tick: self.deaths_this_tick,
            tasks_completed_this_tick: self.tasks_completed_this_tick,
            avg_genome_length: if count > 0 { total_genome_len as f64 / count as f64 } else { 0.0 },
            avg_age: if count > 0 { total_age as f64 / count as f64 } else { 0.0 },
            total_divisions: total_div,
            total_tasks_completed: total_tasks,
            occupied_cells: self.world.occupied_count(),
            ticks_per_sec,
        }
    }

    // ── 快照 ────────────────────────────────────────────────────

    fn build_snapshot_command(&self) -> SnapshotCommand {
        let genome_data: Vec<(usize, Vec<u8>)> = self
            .population
            .iter_alive_with_id()
            .map(|(id, org)| {
                let bytes: Vec<u8> = org.genome.iter().map(|&i| i as u8).collect();
                (id.0, bytes)
            })
            .collect();

        let positions: Vec<(usize, usize, usize)> = self
            .population
            .iter_alive_with_id()
            .filter_map(|(id, _)| {
                self.world.position_of(id).map(|pos| (id.0, pos.x, pos.y))
            })
            .collect();

        SnapshotCommand::Save {
            tick: self.tick,
            rng_seed: 0,
            total_born: self.population.total_born,
            total_died: self.population.total_died,
            genome_data,
            positions,
        }
    }
}

// ═══════════════════════════════════════════════════════════════════
// 工具函数
// ═══════════════════════════════════════════════════════════════════

fn humantime(total_secs: u64) -> String {
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    let s = total_secs % 60;
    if h > 0 {
        format!("{}:{:02}:{:02}", h, m, s)
    } else {
        format!("{:02}:{:02}", m, s)
    }
}

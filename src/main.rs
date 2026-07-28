//! Avida-rs: 单线程、单世界数字生命演化模拟器。
//!
//! 架构：
//! - **主线程**: 演化循环，全力占用单核 CPU
//! - **日志线程**: 统计写入 + 文件轮转
//! - **快照线程**: 定期 serde 完整状态快照
//!
//! 线程间通信全部走 `std::sync::mpsc::sync_channel`。
//! 主循环绝不阻塞 —— 通道满了就丢弃旧数据。

mod config;
mod cpu;
mod genome;
mod logger;
mod organism;
mod population;
mod simulation;
mod snapshot;
mod task;
mod types;
mod world;

use simulation::Simulation;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;

fn main() {
    // ── 解析命令行 ──────────────────────────────────────────────
    let args: Vec<String> = std::env::args().collect();
    let seed: Option<u64> = args
        .iter()
        .position(|a| a == "--seed" || a == "-s")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok());

    if let Some(s) = seed {
        eprintln!("[启动] 随机种子: {}", s);
    } else {
        eprintln!("[启动] 使用默认种子 (--seed <值> 可指定)");
    }

    // ── 通道 ────────────────────────────────────────────────────
    let (log_tx, log_rx) = mpsc::sync_channel::<simulation::LogCommand>(16);
    let (snapshot_tx, snapshot_rx) = mpsc::sync_channel::<simulation::SnapshotCommand>(4);

    // ── 关闭信号 ────────────────────────────────────────────────
    let running = Arc::new(AtomicBool::new(true));

    let running_for_handler = running.clone();
    ctrlc::set_handler(move || {
        eprintln!("\n[关闭] 收到 Ctrl+C — 完成当前 tick 后退出...");
        running_for_handler.store(false, Ordering::SeqCst);
    })
    .expect("无法设置 Ctrl+C 信号处理");

    // ── 后台线程 ────────────────────────────────────────────────

    // 日志线程
    let running_log = running.clone();
    let log_handle = thread::spawn(move || {
        logger::run_logger(log_rx, running_log);
    });

    // 快照线程
    let running_snap = running.clone();
    let snap_handle = thread::spawn(move || {
        snapshot::run_snapshot(snapshot_rx, running_snap);
    });

    // ── 启动信息 ────────────────────────────────────────────────
    eprintln!("[启动] 演化循环初始化中...");
    eprintln!(
        "[启动] 世界: {}×{} = {} 格",
        config::WORLD_WIDTH,
        config::WORLD_HEIGHT,
        config::WORLD_SIZE
    );
    eprintln!("[启动] 初始种群: {}", config::INITIAL_POPULATION);
    eprintln!(
        "[启动] 基础周期: {} 指令/tick, 解题奖励: +{} 周期, 上限: {}",
        config::BASE_CYCLES_PER_TICK,
        config::TASK_BONUS_CYCLES,
        config::MAX_BONUS_CYCLES,
    );
    eprintln!(
        "[启动] 突变率: 点突变 1/{}, 插入 1/{}, 删除 1/{}",
        config::POINT_MUTATION_RATE_DENOM,
        config::INSERTION_MUTATION_RATE_DENOM,
        config::DELETION_MUTATION_RATE_DENOM,
    );

    // ── 主演化循环 ──────────────────────────────────────────────
    let mut sim = Simulation::new(log_tx, snapshot_tx, running.clone(), seed);

    eprintln!("[启动] 演化循环开始。按 Ctrl+C 停止。\n");
    sim.run();

    // ── 关闭 ────────────────────────────────────────────────────
    let final_stats = sim.gather_stats();
    eprintln!(
        "\n[关闭] 模拟停止于 tick {}。最终种群: {}",
        sim.tick,
        sim.population.alive_count()
    );
    eprintln!(
        "[关闭] 总计: 出生 {}  死亡 {}  解题 {}",
        final_stats.total_born,
        final_stats.total_died,
        final_stats.total_tasks_completed,
    );

    let _ = sim.log_tx.send(simulation::LogCommand::Shutdown);
    let _ = sim.snapshot_tx.send(simulation::SnapshotCommand::Shutdown);

    let _ = log_handle.join();
    let _ = snap_handle.join();

    eprintln!("[关闭] 所有线程已退出。再见。");
}

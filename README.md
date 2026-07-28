# Avida-rs

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.80%2B-orange.svg)](https://www.rust-lang.org)
[![Tests](https://img.shields.io/badge/tests-12%2F12-brightgreen.svg)](.)

**单线程、单世界数字生命演化模拟器 / Single-threaded, single-world digital life evolution simulator**

严格遵循 [Avida](https://avida.devosoft.org/) 核心范式：每个有机体拥有隔离虚拟 CPU，基因组为可执行指令序列，繁殖必须由基因组主动执行分裂指令触发，适应度由运行行为与环境交互**自发涌现**——不设外部适应度函数。

---

## 目录 / Table of Contents

- [核心范式 / Core Paradigm](#核心范式--core-paradigm)
- [架构 / Architecture](#架构--architecture)
- [指令集 / Instruction Set](#指令集--instruction-set)
- [快速开始 / Quick Start](#快速开始--quick-start)
- [配置 / Configuration](#配置--configuration)
- [输出解读 / Reading the Output](#输出解读--reading-the-output)
- [项目结构 / Project Structure](#项目结构--project-structure)
- [性能 / Performance](#性能--performance)
- [许可证 / License](#许可证--license)

---

## 核心范式 / Core Paradigm

| 原则 Principle | 实现 Implementation |
|---|---|
| **自复制驱动的演化** | 繁殖仅由 `HDivide` 指令触发，框架不强制任何个体繁殖。无传统 GA 的"选择算子" |
| **隔离虚拟 CPU** | 每有机体持独立 CPU（AX/BX/CX 寄存器、栈、读写头），差异化纯粹来自基因组 |
| **突变仅在复制时** | 子代基因组在 HCopy 过程中施加点突变（1/100）、插入（1/500）、删除（1/500） |
| **任务奖励回路** | 完成逻辑运算任务 → 获得额外 CPU 周期奖励 → 更多指令执行 → 更多繁殖机会 |
| **空间局部竞争** | 50×50 环形网格，单格单个体。新生子代抢占 8 邻域空位，占位冲突时淘汰机制 |
| **适应度涌现** | 无外部适应度函数。FIT = 累计解题数，由运行行为自然累积 |

> **Evolution driven by self-replication**: Reproduction occurs only via the `HDivide` instruction. No external selection operator.  
> **Isolated virtual CPU**: Each organism has independent registers, stack, and heads.  
> **Mutation at copy time only**: Point (1/100), insertion (1/500), deletion (1/500) per copied instruction.  
> **Task reward feedback loop**: Solve logic tasks → earn bonus CPU cycles → more execution → more reproduction chances.  
> **Spatial local competition**: 50×50 toroidal grid, one organism per cell, offspring compete for 8 neighboring cells.  
> **Emergent fitness**: No external fitness function. FIT = accumulated task solutions.

---

## 架构 / Architecture

```
┌──────────────────────────────────────────────────┐
│                    主线程 Main Thread              │
│  ┌──────────────────────────────────────────────┐ │
│  │           演化循环 Evolution Loop             │ │
│  │  Phase 1: 刷新任务输入                        │ │
│  │  Phase 2: 遍历有机体，执行指令 (32~96/tick)    │ │
│  │  Phase 3: 解题 → 注入奖励周期池               │ │
│  │  Phase 4: HDivide → 突变复制 → 空间竞争       │ │
│  │  Phase 5: 定期淘汰 + 统计 + 快照              │ │
│  └──────────────────────────────────────────────┘ │
│                         │                          │
│              sync_channel (非阻塞)                  │
│         ┌───────────────┼───────────────┐          │
│         ▼               ▼               ▼          │
│  ┌──────────┐   ┌──────────┐   ┌──────────┐       │
│  │ 日志线程  │   │ 快照线程  │   │ stderr   │       │
│  │ Logger   │   │ Snapshot │   │ Console  │       │
│  │ 文件轮转  │   │ Serde   │   │ 统计输出  │       │
│  └──────────┘   └──────────┘   └──────────┘       │
└──────────────────────────────────────────────────┘
```

- **主线程**：单线程演化循环，零 I/O 阻塞，通过 `sync_channel::try_send` 投递数据
- **日志线程**：带缓冲写入，单文件超 10 MiB 自动轮转，最多保留 5 个历史文件
- **快照线程**：bincode 序列化，临时文件 + 原子重命名，定期清理旧快照
- **零 unsafe**：全部安全 Rust

---

## 指令集 / Instruction Set

40 条指令，`#[repr(u8)]`，解释器编译为跳转表。

| 类别 Category | 指令 Instructions |
|---|---|
| **NOP 模板标记** | `NopA`, `NopB`, `NopC` — 互补匹配 (A↔B, C↔C) |
| **单寄存器运算** | `Inc`, `Dec`, `Not`, `Shl`, `Shr` — 操作 AX |
| **双寄存器 ALU** | `Add`, `Sub`, `Mul`, `Div`, `Mod`, `Nand`, `And`, `Or`, `Xor` — AX = AX op BX |
| **栈操作** | `Push`, `Pop` — 操作 AX |
| **寄存器传送** | `MovAB`, `MovBA`, `MovAC`, `MovCA`, `MovBC`, `MovCB`, `SwapAB`, `SwapAC`, `SwapBC` |
| **立即数加载** | `LoadImm` — 下一条指令作为 u32 值载入 AX |
| **条件跳转** | `IfLess`, `IfGreater`, `IfEqual` — 比较 AX vs BX，跳过下一条 |
| **无条件跳转** | `Jump`, `JumpBack` — 按 AX 值偏移 |
| **头部操作** | `HSearchF`, `HSearchB` — 模板搜索；`HCopy` — 复制指令；`HAlloc` — 分配子代缓冲；`HDivide` — 触发繁殖 |
| **I/O** | `IO` — 读取任务输入 → 写入输出 |

### 九项逻辑任务 / Nine Logic Tasks

`NOT` · `NAND` · `AND` · `ORN` · `OR` · `ANDN` · `NOR` · `XOR` · `EQU`

每 100 tick 刷新随机 32-bit 测试输入 `(a, b)`。有机体通过 `IO` 指令读取输入、写入输出。输出匹配当前任务预期值即解题成功。

---

## 快速开始 / Quick Start

### 前置要求 / Prerequisites

- Rust 1.80+
- `cargo`

### 编译运行 / Build & Run

```bash
# 克隆
git clone https://github.com/Sunset1014/avida-rs.git
cd avida-rs

# 调试模式运行
cargo run

# 高性能 release 模式（推荐）
cargo run --release

# 指定随机种子（可复现）
cargo run --release -- --seed 42

# 运行测试
cargo test --release
```

### 无头模式（服务器长期运行）

程序默认输出统计到 stderr，可直接重定向：

```bash
cargo run --release 2>&1 | tee evolution.log
```

按 `Ctrl+C` 优雅退出，自动保存快照。

---

## 配置 / Configuration

所有参数在 [`src/config.rs`](src/config.rs) 集中管理：

| 参数 Parameter | 默认值 | 说明 |
|---|---|---|
| `WORLD_WIDTH / HEIGHT` | 50×50 | 世界网格尺寸 |
| `INITIAL_POPULATION` | 200 | 初始种子个体数 |
| `INITIAL_GENOME_LENGTH` | 100 | 初始基因组长度 |
| `MAX_GENOME_LENGTH` | 256 | 基因组最大长度 |
| `BASE_CYCLES_PER_TICK` | 32 | 每 tick 基础执行指令数 |
| `TASK_BONUS_CYCLES` | 64 | 解题一次奖励周期 |
| `MAX_BONUS_CYCLES` | 512 | 奖励池上限 |
| `MAX_BONUS_PER_TICK` | 64 | 每 tick 最多消耗奖励 |
| `POINT_MUTATION_RATE_DENOM` | 100 | 点突变概率 = 1/N |
| `INSERTION_MUTATION_RATE_DENOM` | 500 | 插入突变概率 = 1/N |
| `DELETION_MUTATION_RATE_DENOM` | 500 | 删除突变概率 = 1/N |
| `SNAPSHOT_INTERVAL_TICKS` | 100,000 | 快照保存间隔 |
| `HEADLESS_STATS_INTERVAL_TICKS` | 10,000 | 统计输出间隔 |

---

## 输出解读 / Reading the Output

```
[00:07]  UD:    320000  GEN:  1.7/   3  FIT:342.1/12839  ORG: 130  奖励池均值:    3  TPS:  40391  出生: 418003  死亡: 417873
```

| 字段 Field | 含义 Meaning |
|---|---|
| `[00:07]` | 运行时间（分:秒）Wall-clock elapsed |
| `UD` | 更新数 / Update count（当前 tick） |
| `GEN` | 世代深度（平均 / 最大）Generation (avg / max). 始祖=1 |
| `FIT` | 累积解题数（平均 / 最大）Accumulated tasks solved (avg / max) |
| `ORG` | 存活个体数 Alive organisms |
| `奖励池均值` | 奖励周期池平均值 Avg bonus pool. >0 说明选择压力正在运作 |
| `TPS` | 每秒 tick 数 Ticks per second |
| `出生/死亡` | 累计出生/死亡总数 Total births / deaths |

---

## 项目结构 / Project Structure

```
avida-rs/
├── Cargo.toml              # 依赖: serde, bincode, rand, rand_xoshiro, ctrlc
├── Cargo.lock
├── README.md
└── src/
    ├── main.rs             # 入口: 线程调度、信号处理、CLI
    ├── config.rs           # 30+ 可调常量集中管理
    ├── types.rs            # 40 条指令集 + 9 逻辑任务定义
    ├── cpu.rs              # 虚拟 CPU 解释器（最热路径）
    ├── genome.rs           # 突变引擎（点/插入/删除）
    ├── organism.rs         # 有机体结构体
    ├── population.rs       # 对象池（O(1) alloc/free）
    ├── world.rs            # 50×50 环形网格
    ├── task.rs             # 任务定义与验证
    ├── simulation.rs       # 主演化循环
    ├── logger.rs           # 日志线程 + 文件轮转
    └── snapshot.rs         # 快照线程 + Serde 序列化
```

---

## 性能 / Performance

| 指标 Metric | 数值 Value |
|---|---|
| 二进制体积 Binary size | **282 KB** (release, LTO) |
| 演化速率 Tick rate | **~40,000 ticks/sec** |
| 指令吞吐 Instruction throughput | **~2.8 亿指令/秒** (~280M inst/sec) |
| CPU 利用率 | 单核 **~100%**（零 I/O 等待） |
| 内存策略 | 对象池预分配，稳态零堆分配 |
| unsafe 代码 | **零处** |
| 运行稳定性 | 可连续运行数月，无内存泄漏 |

---

## 许可证 / License

MIT — 自由使用、修改、分发。

---

*Inspired by [Avida](https://avida.devosoft.org/) — the digital evolution platform developed at Michigan State University.*

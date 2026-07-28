//! Logic-gate task system.
//!
//! Tasks are the environmental "resource" organisms can exploit.
//! Each task is a logic function f(a,b) → output.  The organism
//! uses IO instructions to read inputs and write an output.
//! If the output matches the expected result, the organism earns
//! bonus CPU cycles — its "metabolic reward" for useful computation.
//!
//! Nine canonical logic tasks mirror the classic Avida suite.

use crate::types::LogicTask;
use rand::Rng;

/// The task suite.  Each organism is currently being tested on one
/// task at a time.  Tasks rotate to keep selection pressure diverse.
pub struct TaskSuite {
    /// Available tasks.
    tasks: &'static [LogicTask; LogicTask::COUNT],
    /// Current input pair used for testing (regenerated per check cycle).
    pub current_a: u32,
    pub current_b: u32,
}

impl TaskSuite {
    pub fn new() -> Self {
        TaskSuite {
            tasks: LogicTask::all(),
            current_a: 0,
            current_b: 0,
        }
    }

    /// Generate new random test inputs.
    pub fn generate_inputs<R: Rng>(&mut self, rng: &mut R) {
        self.current_a = rng.gen();
        self.current_b = rng.gen();
    }

    /// Get the task at a given index.
    #[inline]
    pub fn get_task(&self, index: usize) -> LogicTask {
        self.tasks[index % self.tasks.len()]
    }

    /// Number of tasks.
    #[inline]
    pub fn task_count(&self) -> usize {
        self.tasks.len()
    }

    /// Check whether the organism's output matches the expected result
    /// for its current task and the global inputs.
    #[inline]
    pub fn check(&self, task: LogicTask, output: u32) -> bool {
        let expected = task.evaluate(self.current_a, self.current_b);
        output == expected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_not_task() {
        let task = LogicTask::Not;
        assert_eq!(task.evaluate(0x00000000, 0), 0xFFFFFFFF);
        assert_eq!(task.evaluate(0xFFFFFFFF, 0), 0x00000000);
    }

    #[test]
    fn test_nand_task() {
        let task = LogicTask::Nand;
        assert_eq!(task.evaluate(0xFF00FF00, 0x0F0F0F0F), !(0xFF00FF00 & 0x0F0F0F0F));
    }

    #[test]
    fn test_all_tasks_evaluate() {
        for &task in LogicTask::all() {
            let r = task.evaluate(0x12345678, 0x9ABCDEF0);
            // Just ensure it returns a u32 without panicking.
            let _ = r;
        }
    }
}

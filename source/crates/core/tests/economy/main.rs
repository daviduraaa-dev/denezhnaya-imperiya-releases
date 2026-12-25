//! Экономика против исходной игры и её собственные правила.
//! `economy.json` создаёт `tests/reference/luau.mjs` из сценария `economy.luau`.

mod game;
mod reference;
mod setup;
mod threads;

use std::sync::LazyLock;

use bevy_tasks::{TaskPool, TaskPoolBuilder};
use di_core::Country;

static COUNTRY: LazyLock<Country> = LazyLock::new(|| Country::new(&pool(4)));

fn pool(threads: usize) -> TaskPool {
    TaskPoolBuilder::new().num_threads(threads).build()
}

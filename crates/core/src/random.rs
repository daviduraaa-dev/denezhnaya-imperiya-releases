//! Случайные числа `Random` из Roblox: PCG32, бит в бит. От них зависят города, клетки и фирмы.
//!
//! На каждую часть работы — свой генератор от (зерно мира, назначение, номер), тогда итог не зависит от потоков.

#[derive(Clone, Debug)]
pub struct Random {
    state: u64,
}

impl Random {
    /// `Random.new(seed)`.
    pub fn new(seed: i64) -> Self {
        let mut random = Self { state: 0 };
        random.next_u32();
        random.state = random.state.wrapping_add(seed.cast_unsigned());
        random.next_u32();
        random
    }

    /// Генератор отдельной части работы: `ids` — назначение, день, номер части.
    /// Соседние номера дают несвязанные последовательности (перемешивание splitmix64).
    pub fn part(world_seed: i64, ids: &[u64]) -> Self {
        let mixed = ids.iter().fold(world_seed.cast_unsigned(), |hash, id| {
            let mut x = (hash ^ id).wrapping_add(0x9e37_79b9_7f4a_7c15);
            x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            x ^ (x >> 31)
        });
        Self::new(mixed.cast_signed())
    }

    fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(105);
        let shifted = (((old >> 18) ^ old) >> 27) as u32;
        shifted.rotate_right((old >> 59) as u32)
    }

    /// `NextNumber()`: `0..=1`.
    pub fn number(&mut self) -> f64 {
        let low = u64::from(self.next_u32());
        let high = u64::from(self.next_u32());
        (low | high << 32) as f64 / 2f64.powi(64)
    }

    /// `NextNumber(min, max)`.
    pub fn range(&mut self, min: f64, max: f64) -> f64 {
        let part = self.number();
        min * (1.0 - part) + max * part
    }

    /// `NextInteger(min, max)`: оба края включены.
    pub fn integer(&mut self, min: i32, max: i32) -> i32 {
        let span = u64::from(max.abs_diff(min)) + 1;
        min.wrapping_add(((span * u64::from(self.next_u32())) >> 32) as i32)
    }

    /// Случайный элемент непустого списка.
    pub fn pick<'a, T>(&mut self, list: &'a [T]) -> &'a T {
        &list[self.integer(1, list.len() as i32) as usize - 1]
    }

    /// Перемешивание с конца.
    pub fn shuffle<T>(&mut self, list: &mut [T]) {
        for i in (1..list.len()).rev() {
            list.swap(i, self.integer(1, i as i32 + 1) as usize - 1);
        }
    }
}

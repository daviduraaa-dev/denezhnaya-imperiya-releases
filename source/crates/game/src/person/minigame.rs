//! Мини-игры ручного труда (`client/MiniGame.lua`). Итог — точность 0..1, её проверяет и ограничивает
//! энергией и перерывом `core` (`Command::Work`).
//!
//! В оригинале игр шесть, и у части отделов (реклама, исследования) была общая «останови маркер».
//! Здесь у каждой профессии своя игра по тому, как эта работа делается на самом деле, и всё, что в ней
//! видно, берётся из данных игры: культура и руда отдела, ассортимент и цены магазина, рецепт изделия,
//! вес груза.
//!
//! Логика отдельно от отрисовки: игра отдаёт список фигур [`Shape`] в долях поля, а нажатия получает
//! как [`Input`]. У каждой игры есть [`MiniGame::bot`] — идеальный игрок для проверок без человека.

use di_core::{Building, Product, UnitKind};
use di_lang::{Key, Phrase, num, phrase, price, tr};

use super::equipment::color;
use super::shapes::rgb;
use crate::city::catalog::Rgb;

/// Игрок отошёл: раунд закрывается сам (`MiniGame.play`).
pub const TIMEOUT: f32 = 25.0;
/// Столько итог виден до закрытия.
pub const RESULT_PAUSE: f32 = 0.9;

const GREEN: Rgb = rgb(140, 220, 90);
const CELL: Rgb = rgb(52, 62, 96);
const TEXT: Rgb = rgb(240, 244, 255);
const MUTED: Rgb = rgb(170, 180, 210);
const DANGER: Rgb = rgb(220, 70, 70);
const GOLD: Rgb = rgb(250, 205, 70);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    /// Пробел или щелчок по полю.
    Act,
    /// Кнопка с номером.
    Pick(usize),
}

/// Прямоугольник поля игры: координаты и размер — доли ширины и высоты поля.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub color: Option<Rgb>,
    pub text: String,
    pub text_color: Rgb,
    /// Нажатие — [`Input::Pick`].
    pub button: Option<usize>,
    /// Поворот в градусах (ствол валится, топор замахивается).
    pub turn: f32,
}

impl Shape {
    fn rect(x: f32, y: f32, w: f32, h: f32, color: Rgb) -> Self {
        Self {
            x,
            y,
            w,
            h,
            color: Some(color),
            text: String::new(),
            text_color: TEXT,
            button: None,
            turn: 0.0,
        }
    }

    fn label(x: f32, y: f32, w: f32, h: f32, text: impl Into<String>, color: Rgb) -> Self {
        Self {
            color: None,
            text: text.into(),
            text_color: color,
            ..Self::rect(x, y, w, h, CELL)
        }
    }

    fn button(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        text: impl Into<String>,
        color: Rgb,
        id: usize,
    ) -> Self {
        Self {
            text: text.into(),
            button: Some(id),
            ..Self::rect(x, y, w, h, color)
        }
    }

    fn text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }
}

/// Что известно об отделе: из снимка экономики.
#[derive(Clone, Debug)]
pub struct Context {
    pub unit: UnitKind,
    pub building: Building,
    pub product: Option<Product>,
    /// Ассортимент торгового зала.
    pub goods: Vec<(Product, f64)>,
}

/// Простой генератор: игре хватает, и раунд воспроизводим по зерну.
#[derive(Clone, Debug)]
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            v.swap(i, self.below(i + 1));
        }
    }
}

/// Шкала-маркер, бегающий туда-обратно: 0..1.
fn swing(t: f32) -> f32 {
    0.5 - 0.5 * (t * std::f32::consts::PI).cos()
}

#[derive(Clone, Debug)]
enum Game {
    Chop(Chop),
    Gather(Gather),
    Stack(Stack),
    Cashier(Cashier),
    Assembly(Assembly),
    Flyers(Flyers),
    Titration(Titration),
    Count(Count),
    Underwrite(Underwrite),
    Appraise(Appraise),
}

#[derive(Clone, Debug)]
pub struct MiniGame {
    pub title: Phrase,
    pub hint: Key,
    game: Game,
    rng: Rng,
    pub elapsed: f32,
    result: Option<f64>,
    /// Секунд после итога.
    after: f32,
}

impl MiniGame {
    pub fn new(cx: &Context, seed: u64) -> Self {
        let mut rng = Rng(seed | 1);
        for _ in 0..4 {
            rng.next();
        }
        use UnitKind::*;
        let (game, hint) = match cx.unit {
            Logging => (Game::Chop(Chop::new(&mut rng)), Chop::HINT),
            Crop | Livestock | Mining | Quarrying => (
                Game::Gather(Gather::new(cx)),
                Key("Собирайте годное, пока не пропало; лишнее не трогайте"),
            ),
            Purchase | Sales | Fleet => (
                Game::Stack(Stack::new(cx)),
                Key("Ставьте коробки ровно: жмите, когда коробка над стопкой"),
            ),
            Retail => (
                Game::Cashier(Cashier::new(cx, &mut rng)),
                Key("Пробейте покупку и дайте верную сдачу — быстрая касса продаёт больше"),
            ),
            Manufacture => (
                Game::Assembly(Assembly::new(cx, &mut rng)),
                Key("Запомните техкарту и выполните шаги в том же порядке"),
            ),
            Advertise => (
                Game::Flyers(Flyers::new(&mut rng)),
                Key("Дайте листовку тем, кто смотрит на вас; спешащих не задерживайте"),
            ),
            Research => (
                Game::Titration(Titration::new(cx, &mut rng)),
                if cx.building.def().bank {
                    Key("Остановите прогноз ровно на целевой отметке")
                } else {
                    Key("Титрование: остановите раствор ровно на метке")
                },
            ),
            BankDeposits => (
                Game::Count(Count::new(&mut rng)),
                Key("Отсчитайте вкладчику ровно его сумму и нажмите «Готово»"),
            ),
            BankLending => (
                Game::Underwrite(Underwrite::new(&mut rng)),
                Key("Одобряйте, если платёж не больше 40% выручки заёмщика"),
            ),
            BankMortgage => (
                Game::Appraise(Appraise::new(&mut rng)),
                Key("Оцените квартиру: площадь × цена метра в районе"),
            ),
        };
        Self {
            title: cx.unit.def().work.into(),
            hint,
            game,
            rng,
            elapsed: 0.0,
            result: None,
            after: 0.0,
        }
    }

    pub fn result(&self) -> Option<f64> {
        self.result
    }

    /// Итог показан, окно можно закрыть.
    pub fn closed(&self) -> bool {
        self.result.is_some() && self.after >= RESULT_PAUSE
    }

    pub fn verdict(&self) -> Option<Key> {
        self.result.map(|a| {
            if a >= 0.85 {
                Key("Отлично!")
            } else if a >= 0.5 {
                Key("Хорошо")
            } else {
                Key("Можно лучше")
            }
        })
    }

    pub fn update(&mut self, dt: f32) {
        if self.result.is_some() {
            self.after += dt;
            return;
        }
        self.elapsed += dt;
        let rng = &mut self.rng;
        let done = match &mut self.game {
            Game::Chop(g) => g.update(dt),
            Game::Gather(g) => g.update(dt, rng),
            Game::Stack(g) => g.update(dt),
            Game::Cashier(g) => g.update(dt),
            Game::Assembly(g) => g.update(dt),
            Game::Flyers(g) => g.update(dt, rng),
            Game::Titration(g) => g.update(dt),
            Game::Count(g) => g.update(dt),
            Game::Underwrite(g) => g.update(dt),
            Game::Appraise(g) => g.update(dt),
        };
        if let Some(a) = done {
            self.finish(a);
        } else if self.elapsed >= TIMEOUT {
            self.finish(0.0);
        }
    }

    pub fn input(&mut self, input: Input) {
        if self.result.is_some() {
            return;
        }
        let rng = &mut self.rng;
        let done = match &mut self.game {
            Game::Chop(g) => g.input(input),
            Game::Gather(g) => g.input(input),
            Game::Stack(g) => g.input(input),
            Game::Cashier(g) => g.input(input, rng),
            Game::Assembly(g) => g.input(input),
            Game::Flyers(g) => g.input(input),
            Game::Titration(g) => g.input(input),
            Game::Count(g) => g.input(input, rng),
            Game::Underwrite(g) => g.input(input, rng),
            Game::Appraise(g) => g.input(input, rng),
        };
        if let Some(a) = done {
            self.finish(a);
        }
    }

    /// Игрок бросил игру: смена засчитана как при вышедшем времени, переиграть её нельзя.
    pub fn give_up(&mut self) {
        if self.result.is_none() {
            self.finish(0.0);
        }
    }

    fn finish(&mut self, accuracy: f64) {
        self.result = Some(accuracy.clamp(0.0, 1.0));
    }

    pub fn view(&self) -> Vec<Shape> {
        match &self.game {
            Game::Chop(g) => g.view(),
            Game::Gather(g) => g.view(),
            Game::Stack(g) => g.view(),
            Game::Cashier(g) => g.view(),
            Game::Assembly(g) => g.view(),
            Game::Flyers(g) => g.view(),
            Game::Titration(g) => g.view(),
            Game::Count(g) => g.view(),
            Game::Underwrite(g) => g.view(),
            Game::Appraise(g) => g.view(),
        }
    }

    /// Ход идеального игрока сейчас: для сценарных проверок.
    pub fn bot(&self) -> Option<Input> {
        if self.result.is_some() {
            return None;
        }
        match &self.game {
            Game::Chop(g) => g.bot(),
            Game::Gather(g) => g.bot(),
            Game::Stack(g) => g.bot(),
            Game::Cashier(g) => g.bot(),
            Game::Assembly(g) => g.bot(),
            Game::Flyers(g) => g.bot(),
            Game::Titration(g) => g.bot(),
            Game::Count(g) => g.bot(),
            Game::Underwrite(g) => g.bot(),
            Game::Appraise(g) => g.bot(),
        }
    }
}

/// Полоса с бегающим маркером и зелёной зоной посередине.
fn timing_bar(out: &mut Vec<Shape>, y: f32, zone: f32, pos: f32) {
    out.push(Shape::rect(0.0, y, 1.0, 0.14, CELL));
    out.push(Shape::rect(0.5 - zone / 2.0, y, zone, 0.14, GREEN));
    out.push(Shape::rect(0.49, y, 0.02, 0.14, GOLD));
    out.push(Shape::rect(pos - 0.006, y - 0.03, 0.012, 0.2, TEXT));
}

// ---------------------------------------------------------------------------
// Рубка: подпил, подруб и валочный рез — три удара в такт, зона с каждым уже.

#[derive(Clone, Debug)]
struct Chop {
    t: f32,
    speed: f32,
    hits: usize,
    sum: f64,
    swing_left: f32,
}

impl Chop {
    const HINT: Key = Key("Подпил, подруб, валочный рез: бейте, когда маркер в зелёной зоне");
    const ZONES: [f32; 3] = [0.32, 0.24, 0.16];
    const STAGES: [Key; 3] = [Key("Подпил"), Key("Подруб"), Key("Валочный рез")];

    fn new(rng: &mut Rng) -> Self {
        Self {
            t: rng.unit() * 2.0,
            speed: 1.5,
            hits: 0,
            sum: 0.0,
            swing_left: 0.0,
        }
    }
    fn pos(&self) -> f32 {
        swing(self.t)
    }
    fn update(&mut self, dt: f32) -> Option<f64> {
        self.t += dt * self.speed;
        self.swing_left = (self.swing_left - dt).max(0.0);
        None
    }
    fn input(&mut self, input: Input) -> Option<f64> {
        if input != Input::Act || self.hits >= 3 {
            return None;
        }
        let zone = Self::ZONES[self.hits];
        let acc = (1.0 - (self.pos() - 0.5).abs() / (zone * 1.6)).clamp(0.0, 1.0);
        self.hits += 1;
        self.sum += f64::from(acc);
        self.swing_left = 0.15;
        self.speed += 0.35;
        (self.hits >= 3).then_some(self.sum / 3.0)
    }
    fn view(&self) -> Vec<Shape> {
        let mut out = Vec::new();
        let lean = if self.hits >= 3 { 14.0 } else { 0.0 };
        let mut trunk = Shape::rect(0.46, 0.06, 0.08, 0.52, rgb(130, 90, 55));
        trunk.turn = lean;
        out.push(trunk);
        let mut crown = Shape::rect(0.40, 0.0, 0.2, 0.14, rgb(70, 150, 70));
        crown.turn = lean;
        out.push(crown);
        let notch = 0.08 * self.hits as f32 / 3.0;
        out.push(Shape::rect(0.46, 0.42, notch, 0.06, rgb(225, 190, 140)));
        let mut axe = Shape::label(0.57, 0.24, 0.12, 0.14, "🪓", TEXT);
        axe.text = tr!("топор");
        axe.turn = if self.swing_left > 0.0 { -40.0 } else { 0.0 };
        out.push(axe);
        let stage = Self::STAGES[self.hits.min(2)];
        out.push(Shape::label(
            0.0,
            0.6,
            1.0,
            0.1,
            tr!(
                "{stage} · удар {number} из 3",
                stage,
                number = (self.hits + 1).min(3)
            ),
            MUTED,
        ));
        timing_bar(&mut out, 0.76, Self::ZONES[self.hits.min(2)], self.pos());
        out
    }
    fn bot(&self) -> Option<Input> {
        ((self.pos() - 0.5).abs() < 0.015).then_some(Input::Act)
    }
}

// ---------------------------------------------------------------------------
// Сбор: в девяти лунках появляется годное и негодное.

#[derive(Clone, Debug)]
struct Item {
    good: bool,
    expire: f32,
}

#[derive(Clone, Debug)]
struct Gather {
    good: (String, Rgb),
    bad: (String, Rgb),
    ground: Rgb,
    holes: [Option<Item>; 9],
    now: f32,
    next: f32,
    spawned_good: u32,
    hits: u32,
    mistakes: u32,
}

impl Gather {
    const DURATION: f32 = 7.0;
    const LIFE: f32 = 1.1;
    const EVERY: f32 = 0.55;

    fn new(cx: &Context) -> Self {
        let p = cx.product;
        // ключом, а не готовым словом: от его рода зависит «спелое»
        let name = p.map_or(Key("Урожай"), |p| p.def().name);
        let c = p.map_or(rgb(230, 195, 80), color);
        let soil = rgb(95, 65, 40);
        let rock = rgb(80, 75, 72);
        let (good, bad, ground) = match (cx.unit, p) {
            (UnitKind::Livestock, Some(Product::Eggs)) => (
                (tr!("Яйцо"), c),
                (tr!("Курица на гнезде"), rgb(250, 250, 245)),
                rgb(200, 170, 90),
            ),
            (UnitKind::Livestock, Some(Product::Cattle)) => (
                (tr!("Голоден"), rgb(230, 150, 60)),
                (tr!("Сыт"), rgb(120, 170, 110)),
                rgb(120, 150, 70),
            ),
            (UnitKind::Livestock, _) => (
                (tr!("Пора доить"), c),
                (tr!("Уже подоена"), rgb(150, 150, 150)),
                rgb(120, 150, 70),
            ),
            (UnitKind::Mining, _) => (
                (name.into(), c),
                (tr!("Пустая порода"), rgb(120, 115, 110)),
                rock,
            ),
            (UnitKind::Quarrying, _) => (
                (name.into(), c),
                (tr!("Корни и мусор"), rgb(110, 80, 50)),
                rock,
            ),
            _ => (
                (tr!("{name}: спелое", name), c),
                (tr!("Зелёное"), rgb(90, 170, 70)),
                soil,
            ),
        };
        Self {
            good,
            bad,
            ground,
            holes: Default::default(),
            now: 0.0,
            next: 0.0,
            spawned_good: 0,
            hits: 0,
            mistakes: 0,
        }
    }
    fn update(&mut self, dt: f32, rng: &mut Rng) -> Option<f64> {
        self.now += dt;
        for h in &mut self.holes {
            if h.as_ref().is_some_and(|i| self.now > i.expire) {
                *h = None;
            }
        }
        if self.now >= Self::DURATION {
            let score = f64::from(self.hits) - 0.5 * f64::from(self.mistakes);
            return Some(score / f64::from(self.spawned_good.max(1)));
        }
        if self.now >= self.next {
            self.next = self.now + Self::EVERY;
            let free: Vec<usize> = (0..9).filter(|&i| self.holes[i].is_none()).collect();
            if !free.is_empty() {
                let at = free[rng.below(free.len())];
                let good = rng.unit() < 0.72;
                self.spawned_good += u32::from(good);
                self.holes[at] = Some(Item {
                    good,
                    expire: self.now + Self::LIFE,
                });
            }
        }
        None
    }
    fn input(&mut self, input: Input) -> Option<f64> {
        if let Input::Pick(i) = input
            && let Some(item) = self.holes.get_mut(i).and_then(Option::take)
        {
            if item.good {
                self.hits += 1;
            } else {
                self.mistakes += 1;
            }
        }
        None
    }
    fn view(&self) -> Vec<Shape> {
        let mut out = Vec::new();
        for i in 0..9 {
            let (x, y) = ((i % 3) as f32 / 3.0, (i / 3) as f32 / 3.0);
            let mut hole = Shape::rect(
                x + 0.01,
                y + 0.015,
                1.0 / 3.0 - 0.02,
                1.0 / 3.0 - 0.03,
                self.ground,
            );
            if let Some(item) = &self.holes[i] {
                let (text, c) = if item.good { &self.good } else { &self.bad };
                hole = Shape::button(hole.x, hole.y, hole.w, hole.h, text.clone(), *c, i);
                hole.text_color = if luma(*c) > 0.6 {
                    rgb(30, 30, 30)
                } else {
                    TEXT
                };
            }
            out.push(hole);
        }
        out
    }
    fn bot(&self) -> Option<Input> {
        self.holes
            .iter()
            .position(|h| h.as_ref().is_some_and(|i| i.good))
            .map(Input::Pick)
    }
}

fn luma(c: Rgb) -> f32 {
    (0.3 * f32::from(c[0]) + 0.59 * f32::from(c[1]) + 0.11 * f32::from(c[2])) / 255.0
}

// ---------------------------------------------------------------------------
// Погрузка: коробка едет над стопкой; четыре коробки ровной стопкой.

#[derive(Clone, Debug)]
struct Stack {
    label: String,
    t: f32,
    speed: f32,
    placed: Vec<f32>,
    sum: f64,
}

impl Stack {
    const BOX: f32 = 0.16;
    const COUNT: usize = 4;

    fn new(cx: &Context) -> Self {
        let label = match cx.product {
            Some(p) => {
                // вес места — по весу единицы товара, не больше того, что поднимает человек
                let units = (25.0 / p.def().kg).floor().max(1.0);
                let kg = (units * p.def().kg).min(p.def().kg.max(25.0));
                tr!(
                    "{product} · {kg} кг",
                    product = p.def().name,
                    kg = num(kg, 0)
                )
            }
            None => tr!("Груз · 20 кг"),
        };
        Self {
            label,
            t: 0.0,
            speed: 1.2,
            placed: Vec::new(),
            sum: 0.0,
        }
    }
    fn max_x(&self) -> f32 {
        1.0 - Self::BOX
    }
    fn x(&self) -> f32 {
        self.max_x() * swing(self.t)
    }
    fn update(&mut self, dt: f32) -> Option<f64> {
        self.t += dt * self.speed;
        None
    }
    fn input(&mut self, input: Input) -> Option<f64> {
        if input != Input::Act || self.placed.len() >= Self::COUNT {
            return None;
        }
        let off = (self.x() - self.max_x() / 2.0).abs();
        let acc = (1.0 - off / (Self::BOX * 0.9)).clamp(0.0, 1.0);
        self.placed.push(self.x());
        self.sum += f64::from(acc);
        self.speed += 0.3;
        (self.placed.len() >= Self::COUNT).then_some(self.sum / Self::COUNT as f64)
    }
    fn view(&self) -> Vec<Shape> {
        let mut out = Vec::new();
        let bh = 0.15;
        let pallet_w = Self::BOX + 0.06;
        out.push(Shape::rect(
            0.5 - pallet_w / 2.0,
            0.95,
            pallet_w,
            0.05,
            rgb(170, 130, 80),
        ));
        for (i, x) in self.placed.iter().enumerate() {
            let y = 0.95 - (i + 1) as f32 * bh;
            out.push(Shape::rect(*x, y, Self::BOX, bh - 0.01, rgb(196, 150, 96)).text(""));
            out.push(Shape::rect(
                x + Self::BOX / 2.0 - 0.01,
                y,
                0.02,
                bh - 0.01,
                rgb(228, 205, 150),
            ));
        }
        if self.placed.len() < Self::COUNT {
            out.push(Shape::rect(
                self.x(),
                0.0,
                Self::BOX,
                bh - 0.01,
                rgb(196, 150, 96),
            ));
            out.push(Shape::rect(
                self.x() + Self::BOX / 2.0 - 0.01,
                0.0,
                0.02,
                bh - 0.01,
                rgb(228, 205, 150),
            ));
        }
        out.push(Shape::label(
            0.0,
            0.18,
            1.0,
            0.1,
            tr!(
                "{cargo} · место {place} из {total}",
                cargo = &self.label,
                place = (self.placed.len() + 1).min(Self::COUNT),
                total = Self::COUNT
            ),
            MUTED,
        ));
        out
    }
    fn bot(&self) -> Option<Input> {
        ((self.x() - self.max_x() / 2.0).abs() < 0.008).then_some(Input::Act)
    }
}

// ---------------------------------------------------------------------------
// Касса: корзина покупателя из ассортимента магазина, затем сдача.

#[derive(Clone, Debug)]
struct Customer {
    basket: Vec<usize>,
    scanned: Vec<bool>,
    paid: f64,
    change: [f64; 3],
}

#[derive(Clone, Debug)]
struct Cashier {
    goods: Vec<(String, f64)>,
    choices: [usize; 4],
    customer: Customer,
    served: u32,
    wrong: u32,
    actions: u32,
    elapsed: f32,
}

impl Cashier {
    const TOTAL: u32 = 4;
    const LIMIT: f32 = 22.0;

    fn new(cx: &Context, rng: &mut Rng) -> Self {
        let mut goods: Vec<(String, f64)> = cx
            .goods
            .iter()
            .map(|(p, price)| (p.def().name.to_string(), (*price).max(0.5)))
            .collect();
        // магазину без ассортимента — его основной товар или типичная корзина
        if goods.is_empty() {
            let fallback = [Product::Milk, Product::Eggs, Product::Fuel];
            goods = fallback
                .iter()
                .chain(cx.product.iter())
                .map(|p| (p.def().name.to_string(), p.def().base_price))
                .collect();
        }
        goods.dedup_by(|a, b| a.0 == b.0);
        let mut c = Self {
            goods,
            choices: [0; 4],
            customer: Customer {
                basket: vec![],
                scanned: vec![],
                paid: 0.0,
                change: [0.0; 3],
            },
            served: 0,
            wrong: 0,
            actions: 0,
            elapsed: 0.0,
        };
        c.next_customer(rng);
        c
    }

    fn total(&self) -> f64 {
        self.customer.basket.iter().map(|&i| self.goods[i].1).sum()
    }

    fn next_customer(&mut self, rng: &mut Rng) {
        let n = self.goods.len();
        let count = 1 + rng.below(3.min(n));
        let mut pool: Vec<usize> = (0..n).collect();
        rng.shuffle(&mut pool);
        let basket: Vec<usize> = pool.iter().copied().take(count).collect();
        // на кнопках — корзина и чужие товары
        let mut choices: Vec<usize> = basket.clone();
        for &i in &pool {
            if choices.len() >= 4 {
                break;
            }
            if !choices.contains(&i) {
                choices.push(i);
            }
        }
        while choices.len() < 4 {
            choices.push(pool[choices.len() % n]);
        }
        rng.shuffle(&mut choices);
        self.choices = [choices[0], choices[1], choices[2], choices[3]];
        self.customer.basket = basket;
        self.customer.scanned = vec![false; self.customer.basket.len()];
        let total = self.total();
        let notes = [5.0, 10.0, 20.0, 50.0, 100.0, 500.0, 1000.0, 5000.0];
        let paid = notes
            .iter()
            .copied()
            .find(|&b| b > total)
            .unwrap_or(((total / 1000.0).ceil() + 1.0) * 1000.0);
        let right = paid - total;
        let mut change = [
            right,
            right + 10.0_f64.min(paid * 0.1).max(1.0),
            (right - 5.0).abs().max(0.5),
        ];
        if change[2] == change[0] {
            change[2] = right + 1.0;
        }
        rng.shuffle(&mut change);
        self.customer.paid = paid;
        self.customer.change = change;
    }

    fn scanning(&self) -> bool {
        self.customer.scanned.iter().any(|s| !s)
    }

    fn finish(&self) -> f64 {
        let speed = (1.0 - (self.elapsed - 10.0) / 12.0).clamp(0.4, 1.0);
        // каждая ошибка (не тот товар, не та сдача) — минус 15%
        let care = (1.0 - 0.15 * f64::from(self.wrong)).max(0.0);
        care * f64::from(self.served) / f64::from(Self::TOTAL) * f64::from(speed)
    }

    fn update(&mut self, dt: f32) -> Option<f64> {
        self.elapsed += dt;
        (self.elapsed >= Self::LIMIT).then(|| self.finish())
    }

    fn input(&mut self, input: Input, rng: &mut Rng) -> Option<f64> {
        let Input::Pick(i) = input else { return None };
        if self.scanning() {
            let &good = self.choices.get(i)?;
            let slot = (0..self.customer.basket.len())
                .find(|&k| self.customer.basket[k] == good && !self.customer.scanned[k]);
            match slot {
                Some(k) => {
                    self.customer.scanned[k] = true;
                    self.actions += 1;
                }
                None => self.wrong += 1,
            }
            return None;
        }
        let &given = self.customer.change.get(i.wrapping_sub(10))?;
        let right = self.customer.paid - self.total();
        if (given - right).abs() < 0.005 {
            self.actions += 1;
            self.served += 1;
            if self.served >= Self::TOTAL {
                return Some(self.finish());
            }
            self.next_customer(rng);
        } else {
            self.wrong += 1;
        }
        None
    }

    fn view(&self) -> Vec<Shape> {
        let mut out = Vec::new();
        let c = &self.customer;
        out.push(Shape::label(
            0.0,
            0.0,
            1.0,
            0.1,
            tr!(
                "Покупатель {number} из {total}",
                number = self.served + 1,
                total = Self::TOTAL
            ),
            MUTED,
        ));
        let basket: Vec<String> = c
            .basket
            .iter()
            .zip(&c.scanned)
            .map(|(&g, &s)| {
                format!(
                    "{}{} {}",
                    if s { "• " } else { "" },
                    self.goods[g].0,
                    di_core::format::money(self.goods[g].1)
                )
            })
            .collect();
        out.push(Shape::label(
            0.0,
            0.1,
            1.0,
            0.14,
            tr!("Корзина: {goods}", goods = basket.join(" · ")),
            TEXT,
        ));
        let left = (1.0 - self.elapsed / Self::LIMIT).max(0.0);
        out.push(Shape::rect(0.0, 0.26, left, 0.025, GREEN));
        if self.scanning() {
            for (k, &g) in self.choices.iter().enumerate() {
                out.push(Shape::button(
                    k as f32 * 0.25 + 0.01,
                    0.34,
                    0.23,
                    0.6,
                    self.goods[g].0.clone(),
                    CELL,
                    k,
                ));
            }
        } else {
            out.push(Shape::label(
                0.0,
                0.32,
                1.0,
                0.12,
                tr!(
                    "К оплате {total} · дал {paid} · сдача?",
                    total = money(self.total()),
                    paid = money(c.paid)
                ),
                GOLD,
            ));
            for (k, v) in c.change.iter().enumerate() {
                out.push(Shape::button(
                    k as f32 / 3.0 + 0.01,
                    0.48,
                    1.0 / 3.0 - 0.02,
                    0.46,
                    money(*v),
                    CELL,
                    10 + k,
                ));
            }
        }
        out
    }

    fn bot(&self) -> Option<Input> {
        let c = &self.customer;
        if self.scanning() {
            let need = (0..c.basket.len()).find(|&k| !c.scanned[k])?;
            let good = c.basket[need];
            return self
                .choices
                .iter()
                .position(|&g| g == good)
                .map(Input::Pick);
        }
        let right = c.paid - self.total();
        c.change
            .iter()
            .position(|&v| (v - right).abs() < 0.005)
            .map(|k| Input::Pick(10 + k))
    }
}

/// Деньги с центами, если они есть.
fn money(v: f64) -> String {
    if (v - v.round()).abs() < 0.005 {
        di_core::format::money(v).to_string()
    } else {
        price(v, 2).to_string()
    }
}

// ---------------------------------------------------------------------------
// Сборка по техкарте: шаги — входящие товары рецепта, операция завода, упаковка.

#[derive(Clone, Debug)]
struct Assembly {
    steps: Vec<Phrase>,
    buttons: Vec<Phrase>,
    step: usize,
    t: f32,
    show: f32,
}

impl Assembly {
    fn operation(b: Building) -> Key {
        use Building::*;
        match b {
            FoodPlant => Key("Варка"),
            Dairy => Key("Пастеризация"),
            MeatPlant => Key("Разделка"),
            Confectionery => Key("Выпечка"),
            Drinks => Key("Розлив"),
            Petrochem => Key("Перегонка"),
            TechPlant => Key("Пайка плат"),
            CarPlant => Key("Сварка кузова"),
            _ => Key("Обработка"),
        }
    }

    fn new(cx: &Context, rng: &mut Rng) -> Self {
        let mut steps: Vec<Phrase> = cx
            .product
            .map(|p| {
                p.def()
                    .recipe
                    .iter()
                    .map(|(i, _)| phrase!("Загрузить: {product}", product = i.def().name))
                    .collect()
            })
            .unwrap_or_default();
        if steps.is_empty() {
            steps.push(Key("Загрузить сырьё").into());
        }
        steps.truncate(3);
        steps.push(Self::operation(cx.building).into());
        steps.push(Key("Контроль и упаковка").into());
        let mut buttons = steps.clone();
        // на другом языке воду из рецепта и лишнюю воду тоже нельзя отличить
        let extra: [Phrase; 5] = [
            phrase!("Загрузить: {product}", product = Key("Вода")),
            Key("Покраска").into(),
            Key("Сушка").into(),
            Key("Охлаждение").into(),
            Key("Шлифовка").into(),
        ];
        let mut pool = extra;
        rng.shuffle(&mut pool);
        for e in pool {
            if buttons.len() >= 6 {
                break;
            }
            if !buttons.contains(&e) {
                buttons.push(e);
            }
        }
        rng.shuffle(&mut buttons);
        let show = 0.9 * steps.len() as f32 + 0.6;
        Self {
            steps,
            buttons,
            step: 0,
            t: 0.0,
            show,
        }
    }
    fn update(&mut self, dt: f32) -> Option<f64> {
        self.t += dt;
        (self.t > self.show + 12.0).then_some(self.step as f64 / self.steps.len() as f64)
    }
    fn input(&mut self, input: Input) -> Option<f64> {
        let Input::Pick(i) = input else { return None };
        if self.t < self.show {
            return None;
        }
        let pressed = self.buttons.get(i)?;
        if *pressed == self.steps[self.step] {
            self.step += 1;
            (self.step >= self.steps.len()).then_some(1.0)
        } else {
            Some(self.step as f64 / self.steps.len() as f64)
        }
    }
    fn view(&self) -> Vec<Shape> {
        let mut out = Vec::new();
        let n = self.steps.len();
        if self.t < self.show {
            out.push(Shape::label(
                0.0,
                0.0,
                1.0,
                0.12,
                tr!("Техкарта — запоминайте…"),
                MUTED,
            ));
            let shown = ((self.t / self.show) * (n as f32 + 0.5)).ceil() as usize;
            for (i, s) in self.steps.iter().enumerate().take(shown.min(n)) {
                out.push(
                    Shape::rect(0.02, 0.14 + i as f32 * 0.16, 0.96, 0.14, rgb(40, 40, 45))
                        .text(format!("{}. {s}", i + 1)),
                );
            }
        } else {
            out.push(Shape::label(
                0.0,
                0.0,
                1.0,
                0.12,
                tr!(
                    "Выполните по порядку: шаг {step} из {total}",
                    step = self.step + 1,
                    total = n
                ),
                MUTED,
            ));
            for (i, s) in self.steps.iter().enumerate().take(self.step) {
                out.push(
                    Shape::rect(
                        i as f32 / n as f32 + 0.005,
                        0.14,
                        1.0 / n as f32 - 0.01,
                        0.16,
                        rgb(60, 120, 80),
                    )
                    .text(tr!("готово: {step}", step = s)),
                );
            }
            for (i, b) in self.buttons.iter().enumerate() {
                let (x, y) = ((i % 3) as f32 / 3.0, 0.38 + (i / 3) as f32 * 0.31);
                out.push(Shape::button(
                    x + 0.01,
                    y,
                    1.0 / 3.0 - 0.02,
                    0.28,
                    b.clone(),
                    CELL,
                    i,
                ));
            }
        }
        out
    }
    fn bot(&self) -> Option<Input> {
        if self.t < self.show {
            return None;
        }
        self.buttons
            .iter()
            .position(|b| *b == self.steps[self.step])
            .map(Input::Pick)
    }
}

// ---------------------------------------------------------------------------
// Листовки: прохожие идут по улице; заинтересованные смотрят на промоутера.

#[derive(Clone, Debug)]
struct Passer {
    x: f32,
    lane: usize,
    keen: bool,
    served: bool,
}

#[derive(Clone, Debug)]
struct Flyers {
    people: Vec<Passer>,
    t: f32,
    next: f32,
    keen_total: u32,
    good: u32,
    bad: u32,
}

impl Flyers {
    const DURATION: f32 = 9.0;
    const SPEED: f32 = 0.28;

    fn new(rng: &mut Rng) -> Self {
        Self {
            people: Vec::new(),
            t: 0.0,
            next: rng.unit() * 0.3,
            keen_total: 0,
            good: 0,
            bad: 0,
        }
    }
    fn update(&mut self, dt: f32, rng: &mut Rng) -> Option<f64> {
        self.t += dt;
        for p in &mut self.people {
            p.x += dt * Self::SPEED * if p.keen { 1.0 } else { 1.6 };
        }
        self.people.retain(|p| p.x < 1.1);
        if self.t < Self::DURATION - 2.5 && self.t >= self.next {
            self.next = self.t + 0.55 + rng.unit() * 0.45;
            let keen = rng.unit() < 0.55;
            self.keen_total += u32::from(keen);
            self.people.push(Passer {
                x: -0.12,
                lane: rng.below(2),
                keen,
                served: false,
            });
        }
        (self.t >= Self::DURATION).then(|| {
            (f64::from(self.good) - 0.5 * f64::from(self.bad)) / f64::from(self.keen_total.max(1))
        })
    }
    fn input(&mut self, input: Input) -> Option<f64> {
        if let Input::Pick(i) = input
            && let Some(p) = self.people.get_mut(i)
            && !p.served
        {
            p.served = true;
            if p.keen {
                self.good += 1;
            } else {
                self.bad += 1;
            }
        }
        None
    }
    fn view(&self) -> Vec<Shape> {
        let mut out = vec![
            Shape::rect(0.0, 0.15, 1.0, 0.7, rgb(70, 72, 80)),
            Shape::rect(0.0, 0.48, 1.0, 0.02, rgb(200, 200, 200)),
            Shape::label(0.42, 0.86, 0.16, 0.14, tr!("Вы"), GOLD),
        ];
        for (i, p) in self.people.iter().enumerate() {
            let y = 0.18 + p.lane as f32 * 0.34;
            let (text, c) = match (p.served, p.keen) {
                (true, _) => (tr!("взял"), rgb(90, 150, 90)),
                (false, true) => (tr!("смотрит {eyes}", eyes = "👀"), rgb(90, 160, 230)),
                (false, false) => (tr!("спешит"), rgb(150, 110, 110)),
            };
            let mut s = Shape::button(p.x, y, 0.12, 0.28, text, c, i);
            s.text = s.text.replace(" 👀", "");
            out.push(s);
        }
        out
    }
    fn bot(&self) -> Option<Input> {
        self.people
            .iter()
            .position(|p| p.keen && !p.served && p.x > 0.0)
            .map(Input::Pick)
    }
}

// ---------------------------------------------------------------------------
// Титрование: раствор поднимается; остановить на метке. Три колбы, каждая быстрее.

#[derive(Clone, Debug)]
struct Titration {
    targets: [f32; 3],
    level: f32,
    speed: f32,
    round: usize,
    sum: f64,
    bank: bool,
}

impl Titration {
    fn new(cx: &Context, rng: &mut Rng) -> Self {
        let mut t = || 0.45 + rng.unit() * 0.4;
        Self {
            targets: [t(), t(), t()],
            level: 0.0,
            speed: 0.32,
            round: 0,
            sum: 0.0,
            bank: cx.building.def().bank,
        }
    }
    fn update(&mut self, dt: f32) -> Option<f64> {
        self.level += dt * self.speed;
        if self.level > 1.0 {
            // перелили: колба испорчена
            return self.stop(0.0);
        }
        None
    }
    fn stop(&mut self, acc: f64) -> Option<f64> {
        self.sum += acc;
        self.round += 1;
        self.level = 0.0;
        self.speed += 0.1;
        (self.round >= 3).then_some(self.sum / 3.0)
    }
    fn input(&mut self, input: Input) -> Option<f64> {
        if input != Input::Act {
            return None;
        }
        let acc = (1.0 - (self.level - self.targets[self.round]).abs() / 0.15).clamp(0.0, 1.0);
        self.stop(f64::from(acc))
    }
    fn view(&self) -> Vec<Shape> {
        let mut out = Vec::new();
        let target = self.targets[self.round.min(2)];
        let what = if self.bank {
            tr!("Прогноз")
        } else {
            tr!("Колба")
        };
        out.push(Shape::label(
            0.0,
            0.0,
            1.0,
            0.1,
            tr!("{task} {number} из 3", task = what, number = self.round + 1),
            MUTED,
        ));
        let (x, w, top, h) = (0.4, 0.2, 0.12, 0.84);
        out.push(Shape::rect(x, top, w, h, rgb(200, 220, 235)));
        let fill = if self.bank {
            rgb(80, 220, 160)
        } else {
            rgb(230, 90, 200)
        };
        out.push(Shape::rect(
            x + 0.01,
            top + h * (1.0 - self.level),
            w - 0.02,
            h * self.level,
            fill,
        ));
        out.push(Shape::rect(
            x - 0.06,
            top + h * (1.0 - target) - 0.005,
            w + 0.12,
            0.012,
            GOLD,
        ));
        out.push(Shape::label(
            x + w + 0.07,
            top + h * (1.0 - target) - 0.05,
            0.2,
            0.1,
            tr!("метка"),
            GOLD,
        ));
        out
    }
    fn bot(&self) -> Option<Input> {
        ((self.level - self.targets[self.round]).abs() < 0.008).then_some(Input::Act)
    }
}

// ---------------------------------------------------------------------------
// Вклады: отсчитать сумму купюрами.

#[derive(Clone, Debug)]
struct Count {
    goal: f64,
    counted: f64,
    clients: u32,
    exact: u32,
    t: f32,
}

impl Count {
    const NOTES: [f64; 4] = [1000.0, 500.0, 100.0, 50.0];
    const CLIENTS: u32 = 3;

    fn new(rng: &mut Rng) -> Self {
        let mut c = Self {
            goal: 0.0,
            counted: 0.0,
            clients: 0,
            exact: 0,
            t: 0.0,
        };
        c.next(rng);
        c
    }
    fn next(&mut self, rng: &mut Rng) {
        self.goal = 50.0 * (10 + rng.below(70)) as f64;
        self.counted = 0.0;
    }
    fn result(&self) -> f64 {
        let speed = (1.0 - (self.t - 9.0) / 12.0).clamp(0.4, 1.0);
        f64::from(self.exact) / f64::from(Self::CLIENTS) * f64::from(speed)
    }
    fn update(&mut self, dt: f32) -> Option<f64> {
        self.t += dt;
        None
    }
    fn input(&mut self, input: Input, rng: &mut Rng) -> Option<f64> {
        let Input::Pick(i) = input else { return None };
        match i {
            0..4 => self.counted += Self::NOTES[i],
            4 => self.counted = 0.0,
            5 => {
                self.exact += u32::from((self.counted - self.goal).abs() < 0.5);
                self.clients += 1;
                if self.clients >= Self::CLIENTS {
                    return Some(self.result());
                }
                self.next(rng);
            }
            _ => {}
        }
        None
    }
    fn view(&self) -> Vec<Shape> {
        let mut out = vec![
            Shape::label(
                0.0,
                0.0,
                1.0,
                0.1,
                tr!(
                    "Вкладчик {number} из {total}",
                    number = self.clients + 1,
                    total = Self::CLIENTS
                ),
                MUTED,
            ),
            Shape::label(
                0.0,
                0.1,
                1.0,
                0.14,
                tr!("Сумма вклада: {goal}", goal = money(self.goal)),
                TEXT,
            ),
            Shape::label(
                0.0,
                0.24,
                1.0,
                0.12,
                tr!("Отсчитано: {counted}", counted = money(self.counted)),
                if self.counted > self.goal {
                    DANGER
                } else {
                    GOLD
                },
            ),
        ];
        for (i, n) in Self::NOTES.iter().enumerate() {
            out.push(Shape::button(
                i as f32 * 0.25 + 0.01,
                0.4,
                0.23,
                0.3,
                money(*n),
                rgb(80, 140, 90),
                i,
            ));
        }
        out.push(Shape::button(0.01, 0.74, 0.48, 0.24, tr!("Сброс"), CELL, 4));
        out.push(Shape::button(
            0.51,
            0.74,
            0.48,
            0.24,
            tr!("Готово"),
            rgb(60, 110, 200),
            5,
        ));
        out
    }
    fn bot(&self) -> Option<Input> {
        let left = self.goal - self.counted;
        if left.abs() < 0.5 {
            return Some(Input::Pick(5));
        }
        Self::NOTES
            .iter()
            .position(|&n| n <= left + 0.5)
            .map(Input::Pick)
    }
}

// ---------------------------------------------------------------------------
// Кредиты: одобрить, если платёж не больше 40% выручки.

#[derive(Clone, Debug)]
struct Application {
    who: Key,
    revenue: f64,
    payment: f64,
}

#[derive(Clone, Debug)]
struct Underwrite {
    app: Application,
    done: u32,
    right: u32,
    t: f32,
}

impl Underwrite {
    const TOTAL: u32 = 4;
    const LIMIT: f64 = 0.4;
    const WHO: [Key; 6] = [
        Key("Пекарня"),
        Key("Автомастерская"),
        Key("Ферма"),
        Key("Кафе"),
        Key("Типография"),
        Key("Аптека"),
    ];

    fn new(rng: &mut Rng) -> Self {
        let mut u = Self {
            app: Application {
                who: Key(""),
                revenue: 0.0,
                payment: 0.0,
            },
            done: 0,
            right: 0,
            t: 0.0,
        };
        u.next(rng);
        u
    }
    fn next(&mut self, rng: &mut Rng) {
        let revenue = 1000.0 * (20 + rng.below(80)) as f64;
        // доля платежа: заметно ниже или выше порога, без споров на границе
        let share = if rng.unit() < 0.5 {
            0.15 + rng.unit() as f64 * 0.2
        } else {
            0.46 + rng.unit() as f64 * 0.3
        };
        self.app = Application {
            who: Self::WHO[rng.below(Self::WHO.len())],
            revenue,
            payment: (revenue * share / 100.0).round() * 100.0,
        };
    }
    fn approve(&self) -> bool {
        self.app.payment <= self.app.revenue * Self::LIMIT
    }
    fn update(&mut self, dt: f32) -> Option<f64> {
        self.t += dt;
        None
    }
    fn input(&mut self, input: Input, rng: &mut Rng) -> Option<f64> {
        let Input::Pick(i @ 0..2) = input else {
            return None;
        };
        self.right += u32::from((i == 0) == self.approve());
        self.done += 1;
        if self.done >= Self::TOTAL {
            let speed = (1.0 - (self.t - 10.0) / 12.0).clamp(0.4, 1.0);
            return Some(f64::from(self.right) / f64::from(Self::TOTAL) * f64::from(speed));
        }
        self.next(rng);
        None
    }
    fn view(&self) -> Vec<Shape> {
        let a = &self.app;
        vec![
            Shape::label(
                0.0,
                0.0,
                1.0,
                0.1,
                tr!(
                    "Заявка {number} из {total}",
                    number = self.done + 1,
                    total = Self::TOTAL
                ),
                MUTED,
            ),
            Shape::label(
                0.0,
                0.12,
                1.0,
                0.14,
                tr!("Заёмщик: {who}", who = a.who),
                TEXT,
            ),
            Shape::label(
                0.0,
                0.26,
                1.0,
                0.12,
                tr!("Выручка в месяц: {revenue}", revenue = money(a.revenue)),
                TEXT,
            ),
            Shape::label(
                0.0,
                0.38,
                1.0,
                0.12,
                tr!("Платёж по кредиту: {payment}", payment = money(a.payment)),
                GOLD,
            ),
            Shape::button(0.01, 0.6, 0.48, 0.36, tr!("Одобрить"), rgb(60, 140, 80), 0),
            Shape::button(0.51, 0.6, 0.48, 0.36, tr!("Отказать"), DANGER, 1),
        ]
    }
    fn bot(&self) -> Option<Input> {
        Some(Input::Pick(if self.approve() { 0 } else { 1 }))
    }
}

// ---------------------------------------------------------------------------
// Ипотека: оценка квартиры по площади и цене метра.

#[derive(Clone, Debug)]
struct Appraise {
    area: f64,
    per_meter: f64,
    district: Key,
    options: [f64; 3],
    done: u32,
    right: u32,
    t: f32,
}

impl Appraise {
    const TOTAL: u32 = 3;
    const DISTRICTS: [(Key, f64); 4] = [
        (Key("Центр"), 2400.0),
        (Key("Жилой район"), 1500.0),
        (Key("Частный сектор"), 1100.0),
        (Key("У промзоны"), 800.0),
    ];

    fn new(rng: &mut Rng) -> Self {
        let mut a = Self {
            area: 0.0,
            per_meter: 0.0,
            district: Key(""),
            options: [0.0; 3],
            done: 0,
            right: 0,
            t: 0.0,
        };
        a.next(rng);
        a
    }
    fn value(&self) -> f64 {
        self.area * self.per_meter
    }
    fn next(&mut self, rng: &mut Rng) {
        let (name, price) = Self::DISTRICTS[rng.below(4)];
        self.district = name;
        self.per_meter = price;
        self.area = (30 + rng.below(90)) as f64;
        let v = self.value();
        let mut options = [
            v,
            (v * 1.3 / 100.0).round() * 100.0,
            (v * 0.7 / 100.0).round() * 100.0,
        ];
        rng.shuffle(&mut options);
        self.options = options;
    }
    fn update(&mut self, dt: f32) -> Option<f64> {
        self.t += dt;
        None
    }
    fn input(&mut self, input: Input, rng: &mut Rng) -> Option<f64> {
        let Input::Pick(i @ 0..3) = input else {
            return None;
        };
        self.right += u32::from((self.options[i] - self.value()).abs() < 0.5);
        self.done += 1;
        if self.done >= Self::TOTAL {
            let speed = (1.0 - (self.t - 10.0) / 12.0).clamp(0.4, 1.0);
            return Some(f64::from(self.right) / f64::from(Self::TOTAL) * f64::from(speed));
        }
        self.next(rng);
        None
    }
    fn view(&self) -> Vec<Shape> {
        let mut out = vec![
            Shape::label(
                0.0,
                0.0,
                1.0,
                0.1,
                tr!(
                    "Квартира {number} из {total}",
                    number = self.done + 1,
                    total = Self::TOTAL
                ),
                MUTED,
            ),
            Shape::label(
                0.0,
                0.12,
                1.0,
                0.13,
                tr!(
                    "Район: {district} · {price} за м²",
                    district = self.district,
                    price = money(self.per_meter)
                ),
                TEXT,
            ),
            Shape::label(
                0.0,
                0.26,
                1.0,
                0.13,
                tr!("Площадь: {area} м²", area = num(self.area, 0)),
                GOLD,
            ),
        ];
        for (i, v) in self.options.iter().enumerate() {
            out.push(Shape::button(
                i as f32 / 3.0 + 0.01,
                0.5,
                1.0 / 3.0 - 0.02,
                0.44,
                money(*v),
                CELL,
                i,
            ));
        }
        out
    }
    fn bot(&self) -> Option<Input> {
        self.options
            .iter()
            .position(|&v| (v - self.value()).abs() < 0.5)
            .map(Input::Pick)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cx(unit: UnitKind) -> Context {
        let building = Building::ALL
            .iter()
            .copied()
            .find(|b| b.def().units.contains(&unit))
            .unwrap();
        let product = unit
            .def()
            .products
            .and_then(|p| p.first().copied())
            .or(match unit {
                UnitKind::Manufacture => Some(Product::Flour),
                _ => None,
            });
        Context {
            unit,
            building,
            product,
            goods: vec![
                (Product::Milk, 6.5),
                (Product::Eggs, 3.0),
                (Product::Flour, 9.0),
                (Product::Ring, 320.0),
            ],
        }
    }

    /// Каждая игра заканчивается сама; идеальный игрок получает высокую точность, бездействие — низкую.
    #[test]
    fn every_unit_has_a_game_the_bot_wins() {
        for &unit in UnitKind::ALL {
            for seed in [1, 7, 12345] {
                let mut best = MiniGame::new(&cx(unit), seed);
                let mut idle = best.clone();
                let mut frames = 0;
                while best.result().is_none() {
                    best.update(1.0 / 120.0);
                    if let Some(i) = best.bot() {
                        best.input(i);
                    }
                    assert!(!best.view().is_empty());
                    frames += 1;
                    assert!(frames < 120 * 30, "{unit:?} не закончилась");
                }
                while idle.result().is_none() {
                    idle.update(1.0 / 60.0);
                }
                let (b, i) = (best.result().unwrap(), idle.result().unwrap());
                assert!(b >= 0.85, "{unit:?}, зерно {seed}: бот набрал {b}");
                assert!(i <= 0.35, "{unit:?}: без игрока {i}");
                assert_eq!(best.verdict(), Some(Key("Отлично!")));
                assert!(!best.closed());
                best.update(RESULT_PAUSE + 0.01);
                assert!(best.closed());
            }
        }
    }

    #[test]
    fn mistakes_cost_accuracy() {
        // касса: неверная сдача снижает итог
        let mut g = MiniGame::new(&cx(UnitKind::Retail), 3);
        let mut wrong = 0;
        while g.result().is_none() {
            g.update(1.0 / 60.0);
            if let Some(Input::Pick(i)) = g.bot() {
                if i >= 10 && wrong < 2 {
                    g.input(Input::Pick(10 + (i - 10 + 1) % 3));
                    wrong += 1;
                } else {
                    g.input(Input::Pick(i));
                }
            }
        }
        assert!(g.result().unwrap() < 0.85);
        // сборка: ошибка в шаге обрывает сборку
        let mut g = MiniGame::new(&cx(UnitKind::Manufacture), 5);
        while g.bot().is_none() {
            g.update(0.1);
        }
        let Some(Input::Pick(right)) = g.bot() else {
            unreachable!()
        };
        g.input(Input::Pick((right + 1) % 6));
        assert_eq!(g.result(), Some(0.0));
    }

    #[test]
    fn manufacture_follows_the_real_recipe() {
        let g = MiniGame::new(&cx(UnitKind::Manufacture), 9);
        let Game::Assembly(a) = &g.game else {
            unreachable!()
        };
        assert_eq!(a.steps[0], "Загрузить: Пшеница");
        assert_eq!(a.steps.last().unwrap().ru(), "Контроль и упаковка");
    }
}

//! Проверяемые действия игрока. Номера клеток и мест отделов в Rust начинаются с нуля.
//! Действует один игрок — [`Game::player`]. Остальные игроки сетевой партии ждут в [`Game::seats`]:
//! на время своей команды такой игрок меняется с ним местами ([`Game::apply_as`]).
//! Команда не может указать чужой счёт как свой.

mod business;
mod finance;
mod person;

use crate::clock::Speed;
use crate::company::Shipment;
use crate::cosmetics::{CosmeticId, Decor, Looks, Skin};
use crate::country::HaulierId;
use crate::finance::Reply;
use crate::managers::{Limit, Role};
use crate::settings::Settings;
use crate::setup::Setup;
use crate::spirit::Deed;
use crate::{
    Building, BuildingId, CityId, Company, CompanyId, CompanyStage, Country, DepositId, PlotId,
    UnitKind, UnitRef, World,
};
use di_lang::{Key, Phrase, phrase};
use std::time::Duration;

pub use business::UnitAction;
pub use finance::Finance;
pub use person::Location;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum Command {
    Speed(Speed),
    Vsync(bool),
    Build {
        plot: PlotId,
        kind: Building,
        style: u8,
    },
    BuildTemplate {
        plot: PlotId,
        key: String,
        style: u8,
    },
    Demolish(BuildingId),
    SellBuilding(BuildingId),
    SellUnits(BuildingId, u32),
    SetRent(BuildingId, f64),
    AddFloor(BuildingId),
    SetStyle(BuildingId, u8),
    SetUnit(UnitRef, UnitKind),
    RemoveUnit(UnitRef),
    Unit(UnitRef, UnitAction),
    Finance(Finance),
    Travel(CityId),
    ViewCity(Option<CityId>),
    Teleport {
        city: CityId,
        x: f64,
        z: f64,
    },
    Enter(BuildingId),
    AtStation(UnitRef),
    Work(UnitRef, f64),
    Train(crate::Stat),
    Prospect,
    Drive(u32),
    StopDrive,
    FinishDrive(u32),
    Equip(CosmeticId),
    Wear(Option<Building>, Option<Skin>),
    Decorate(Option<Building>, Option<Decor>),
    Settings {
        settings: Settings,
        vsync: bool,
    },
    /// Ответить на ивент компании: его номер и номер ответа с нуля.
    Decide(u32, u8),
    /// Нанять менеджера или уволить.
    Manager(Role, bool),
    /// Задать менеджерам предел.
    ManagerLimit(Limit, f64),
    /// Поднять рабочий дух предприятия.
    Encourage(BuildingId, Deed),
    /// Закрыть экран итогов: победа, разорение или поглощение компании игрока.
    Continue,
    /// Назвать свою компанию.
    Rename(String),
}

/// Реальные часы с начала сеанса. Перерыв между сменами не зависит от ускорения мира.
#[derive(Debug, Clone, Default, PartialEq)]
struct Cooldowns {
    work: Option<Duration>,
    train: Option<Duration>,
    prospect: Option<Duration>,
    /// Когда игрок сел за руль.
    drive: Option<Duration>,
    /// Когда игрок вошёл в сетевую партию; у хозяина — начало сеанса.
    entered: Duration,
}

/// Постоянный ключ игрока сетевой партии: без него в чужую компанию не войти, даже зная имя.
pub type Token = [u8; 16];

/// Игрок сетевой партии, кроме хозяина. Поля до `token` — те же, что у хозяина в [`Game`].
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Seat {
    pub nickname: String,
    pub player: CompanyId,
    pub location: Location,
    pub viewing: Option<CityId>,
    pub looks: Looks,
    pub(crate) prospect_attempt: u64,
    #[serde(skip)]
    cooldowns: Cooldowns,
    /// К клиентам не уходит.
    pub(crate) token: Token,
    /// День мира, когда игрок вышел.
    left: u32,
}

impl Seat {
    /// Другой игрок, каким его видит клиент.
    pub(crate) fn seen(nickname: String, player: CompanyId, looks: Looks) -> Self {
        Self {
            nickname,
            player,
            location: Location::default(),
            viewing: None,
            looks,
            prospect_attempt: 0,
            cooldowns: Cooldowns::default(),
            token: Token::default(),
            left: 0,
        }
    }
}

/// Полное состояние партии. Карта одинакова для всех партий.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Game {
    pub world: World,
    pub player: CompanyId,
    pub speed: Speed,
    pub location: Location,
    pub viewing: Option<CityId>,
    pub settings: Settings,
    pub vsync: bool,
    pub looks: Looks,
    pub(crate) prospect_attempt: u64,
    #[serde(skip)]
    cooldowns: Cooldowns,
    /// Имя игрока в сетевой партии. Пишется отдельно вместе с [`Self::seats`], см. [`crate::save`].
    #[serde(skip)]
    pub nickname: String,
    #[serde(skip)]
    pub seats: Vec<Seat>,
}

impl Game {
    pub fn new(country: &Country, seed: i64) -> Self {
        let mut world = World::new(country, seed);
        let mut c = Company::new(CompanyStage::Sole);
        c.name = phrase!("Моя компания");
        world.companies.push(c);
        Self::seen(world, CompanyId(0), Vec::new())
    }

    /// Партия глазами игрока `player` со значениями по умолчанию.
    pub(crate) fn seen(world: World, player: CompanyId, seats: Vec<Seat>) -> Self {
        Self {
            world,
            player,
            speed: Speed::Normal,
            location: Location::default(),
            viewing: None,
            settings: Settings::default(),
            vsync: true,
            looks: Looks::default(),
            prospect_attempt: 0,
            cooldowns: Cooldowns::default(),
            nickname: String::new(),
            seats,
        }
    }

    /// Новая партия по настройкам: капитал игрока, боты, частота событий.
    /// Настройки должны пройти [`Setup::checked`].
    pub fn with_setup(country: &Country, seed: i64, setup: &Setup) -> Self {
        let mut game = Self::new(country, seed);
        let world = &mut game.world;
        world.setup = *setup;
        world.cities.events = setup.events;
        world.companies[0].cash = setup.start_cash;
        crate::bots::spawn(world, setup);
        game
    }

    pub fn company(&self) -> &Company {
        &self.world.companies[self.player.index()]
    }

    /// Название перевозчика: карго-компания города, свой автопарк или чужая компания.
    pub fn haulier_name(&self, country: &Country, id: HaulierId) -> Phrase {
        match id {
            HaulierId::Hired { owner, .. } => self.world.fleet_name(owner),
            _ => crate::rules::haulier_name(country, self.company(), id),
        }
        .unwrap_or_else(|| phrase!("перевозчик"))
    }

    /// Груз, который игрок везёт сам.
    pub fn driven(&self) -> Option<&Shipment> {
        self.company().shipments.iter().find(|s| s.driving)
    }

    /// Сколько осталось в месторождении: у стоящей шахты — её остаток, иначе то, что ждёт игрока.
    pub fn reserve_left(&self, country: &Country, id: DepositId) -> f64 {
        let plot = country.deposit_plot(id);
        let mut buildings = self.world.companies.iter().flat_map(|c| &c.buildings);
        let mine = buildings.find(|b| {
            matches!(b.kind, Building::Mine | Building::OilWell)
                && !b.stored
                && Some(b.plot) == plot
        });
        mine.map_or_else(|| self.company().reserve_of(country, id), |b| b.reserve)
    }

    fn owner(&mut self) -> &mut Company {
        &mut self.world.companies[self.player.index()]
    }

    pub fn run_day(&mut self, country: &Country, pool: &bevy_tasks::TaskPool) {
        self.world.run_day(country, pool);
        crate::bots::play(self, country, pool);
        let seats = self.seats.iter().map(|s| s.player);
        let players: Vec<_> = seats.chain([self.player]).collect();
        if let Some(new) = self.world.rivals_day(country, &players) {
            crate::bots::settle_in(self, country, new);
        }
        // меры городов чаще касаются предприятий игроков: каждый день — другого по очереди
        let here = players.iter().copied();
        let here: Vec<_> = here
            .filter(|p| *p == self.player || !self.world.companies[p.index()].away)
            .collect();
        for seat in &mut self.seats {
            // партия может оборваться и без выхода игрока
            if !self.world.companies[seat.player.index()].away {
                seat.left = self.world.cities.day;
            }
        }
        let turn = self.world.cities.day as usize % here.len();
        self.world.affairs_day(country, here[turn]);
        // после менеджеров: сегодняшний простой они ещё видят и цен по нему не меняют
        self.managers_day(country);
        self.world.spirit_day(country);
        for n in 0..=self.seats.len() {
            self.swap(n);
            // после банкротства и поглощения игрок начинает заново
            if self.company().day == 0 && !self.company().away {
                self.location = Location::default();
                self.cooldowns = Cooldowns::default();
            }
            self.check_location();
            self.swap(n);
        }
    }

    /// Поменять местами хозяина и игрока `n` (с единицы; 0 — сам хозяин). Повторный вызов
    /// возвращает как было.
    fn swap(&mut self, n: usize) {
        use std::mem::swap;
        let Some(s) = n.checked_sub(1).map(|i| &mut self.seats[i]) else {
            return;
        };
        swap(&mut self.nickname, &mut s.nickname);
        swap(&mut self.player, &mut s.player);
        swap(&mut self.location, &mut s.location);
        swap(&mut self.viewing, &mut s.viewing);
        swap(&mut self.looks, &mut s.looks);
        swap(&mut self.prospect_attempt, &mut s.prospect_attempt);
        swap(&mut self.cooldowns, &mut s.cooldowns);
    }

    /// Игрок вошёл в партию: возвращается в свою компанию или получает новую.
    pub fn join(
        &mut self,
        nickname: &str,
        token: Token,
        now: Duration,
    ) -> Result<CompanyId, Phrase> {
        let same = |name: &str| name.to_lowercase() == nickname.to_lowercase();
        if same(&self.nickname) {
            return Err(phrase!("Так зовут хозяина партии, выберите другое имя"));
        }
        let day = self.world.cities.day;
        if let Some(seat) = self.seats.iter_mut().find(|s| same(&s.nickname)) {
            if seat.token != token {
                return Err(phrase!("Это имя занято другим игроком"));
            }
            seat.cooldowns.entered = now;
            let company = &mut self.world.companies[seat.player.index()];
            if company.away {
                company.away = false;
                // пока игрока не было, сроки его ивентов стояли
                for open in &mut company.affairs.open {
                    open.day += day.saturating_sub(seat.left);
                }
            }
            return Ok(seat.player);
        }
        if self.seats.len() >= crate::net::MAX_COMPANIES {
            return Err(phrase!("В партии нет места для ещё одной компании"));
        }
        let mut company = Company::new(CompanyStage::Sole);
        company.name = phrase!("Компания {nickname}", nickname);
        company.cash = self.world.setup.start_cash;
        let player = CompanyId(self.world.companies.len() as u32);
        self.world.companies.push(company);
        let mut seat = Seat {
            token,
            ..Seat::seen(nickname.into(), player, Looks::default())
        };
        seat.cooldowns.entered = now;
        self.seats.push(seat);
        Ok(player)
    }

    /// Игрок вышел: его компания замирает до возвращения.
    pub fn leave(&mut self, player: CompanyId) {
        let day = self.world.cities.day;
        let company = self.world.companies.get_mut(player.index());
        let seat = self.seats.iter_mut().find(|s| s.player == player);
        if let (Some(company), Some(seat)) = (company.filter(|c| !c.away), seat) {
            company.away = true;
            seat.left = day;
            for shipment in &mut company.shipments {
                shipment.driving = false;
            }
        }
    }

    /// Команда игрока, подключённого по сети. Скорость и настройки экрана меняет только хозяин.
    pub fn apply_as(
        &mut self,
        player: CompanyId,
        country: &Country,
        action: Command,
        now: Duration,
    ) -> Reply {
        let seat = self.seats.iter().position(|s| s.player == player);
        let seat = seat.ok_or(Key("Игрок не найден"))? + 1;
        if self.world.companies[player.index()].away {
            return Err(phrase!("Игрок не в партии"));
        }
        if let Command::Speed(_) = action {
            return Err(phrase!(
                "Скорость времени и паузу меняет только хозяин партии"
            ));
        }
        if matches!(action, Command::Vsync(_) | Command::Settings { .. }) {
            return Err(phrase!("Это меняет только хозяин партии"));
        }
        self.swap(seat);
        let reply = self.apply(country, action, now);
        self.swap(seat);
        reply
    }

    fn check_location(&mut self) {
        if let Location::Inside { building, station } = self.location {
            if self.company().building(building).is_none_or(|b| b.stored) {
                self.location = Location::default();
            } else if station
                .is_some_and(|slot| self.company().unit(UnitRef { building, slot }).is_none())
            {
                self.location = Location::Inside {
                    building,
                    station: None,
                };
            }
        }
    }

    /// `now` задаёт поток симуляции, а не отправитель действия.
    pub fn apply(&mut self, country: &Country, action: Command, now: Duration) -> Reply {
        if self.player.index() >= self.world.companies.len() {
            return Err(phrase!("Компания не найдена"));
        }
        use Command::*;
        let reply = match action {
            Vsync(on) => {
                self.vsync = on;
                Ok(phrase!("Синхронизация изменена"))
            }
            Speed(speed) => {
                self.speed = speed;
                Ok(phrase!("Скорость ×{factor}", factor = speed.factor()))
            }
            Build { plot, kind, style } => self.build(country, plot, kind, None, style),
            BuildTemplate { plot, key, style } => {
                let t =
                    crate::templates::Template::by_key(&key).ok_or(Key("Нет такого шаблона"))?;
                self.build(country, plot, t.building, Some(t), style)
            }
            Demolish(id) => self.remove(country, id, false),
            SellBuilding(id) => self.remove(country, id, true),
            SellUnits(id, n) => self.sell_units(country, id, n),
            SetRent(id, rent) => self.set_rent(country, id, rent),
            AddFloor(id) => self.add_floor(country, id),
            SetStyle(id, style) => {
                let b = self
                    .owner()
                    .building_mut(id)
                    .ok_or(Key("Здание не найдено"))?;
                b.kind.check_style(style)?;
                b.style = style;
                Ok(phrase!("Вид здания изменён"))
            }
            SetUnit(at, kind) => self.set_unit(at, kind),
            RemoveUnit(at) => self.remove_unit(at),
            Unit(at, change) => self.edit_unit(country, at, change),
            Finance(deal) => self.deal(country, deal, now),
            Travel(city) => self.travel(country, city),
            ViewCity(city) => {
                if city.is_some_and(|i| i.index() >= country.cities.len()) {
                    return Err(phrase!("Город не найден"));
                }
                self.viewing = city;
                Ok(phrase!("Режим просмотра изменён"))
            }
            Teleport { city, x, z } => self.teleport(country, city, x, z),
            Enter(id) => self.enter(id),
            AtStation(at) => self.station(at),
            Work(at, accuracy) => self.work(country, at, accuracy, now),
            Train(stat) => self.train(stat, now),
            Prospect => self.prospect(country, now),
            Drive(id) => self.drive(country, id, now),
            StopDrive => self.stop_drive(),
            FinishDrive(id) => self.finish_drive(country, id, now),
            Equip(id) => self.equip(id),
            Wear(kind, skin) => self.wear(kind, skin),
            Decorate(kind, decor) => self.decorate(kind, decor),
            Settings { settings, vsync } => {
                self.settings = settings.sanitized();
                self.vsync = vsync;
                Ok(phrase!("Настройки сохранены"))
            }
            Decide(event, choice) => self.world.decide(self.player, event, choice),
            Manager(role, hire) => self.set_manager(country, role, hire),
            ManagerLimit(limit, value) => self.set_limit(limit, value),
            Encourage(id, deed) => self.encourage(country, self.player, id, deed),
            Continue => {
                let player = self.player;
                self.world.rivalry.recaps.retain(|r| r.company != player);
                Ok(phrase!("Игра продолжается"))
            }
            Rename(name) => self.rename(&name),
        };
        if reply.is_ok() {
            self.check_location();
        }
        reply
    }
}

impl Company {
    fn afford(&self, amount: f64) -> Result<(), Phrase> {
        if self.cash < amount {
            return Err(phrase!(
                "Не хватает денег, нужно {amount}",
                amount = crate::format::money(amount)
            ));
        }
        Ok(())
    }

    fn pay(&mut self, amount: f64) -> Result<(), Phrase> {
        self.afford(amount)?;
        self.spend(amount);
        self.journal.invest(amount);
        Ok(())
    }
}

impl Game {
    /// Действие бота: те же проверки, что у игрока, но только хозяйственные команды.
    /// Место персонажа и перерывы игрока не трогаются.
    pub(crate) fn apply_bot(
        &mut self,
        country: &Country,
        company: CompanyId,
        action: Command,
    ) -> Reply {
        if company.index() >= self.world.companies.len() || company == self.player {
            return Err(phrase!("Компания не найдена"));
        }
        self.act_for(country, company, action)
    }

    /// То же для любой компании: так прогоны баланса играют и за игрока.
    pub(crate) fn act_for(
        &mut self,
        country: &Country,
        company: CompanyId,
        action: Command,
    ) -> Reply {
        let player = std::mem::replace(&mut self.player, company);
        use Command::*;
        let reply = match action {
            Build { plot, kind, style } => self.build(country, plot, kind, None, style),
            BuildTemplate { plot, key, style } => match crate::templates::Template::by_key(&key) {
                Some(t) => self.build(country, plot, t.building, Some(t), style),
                None => Err(phrase!("Нет такого шаблона")),
            },
            Demolish(id) => self.remove(country, id, false),
            SetUnit(at, kind) => self.set_unit(at, kind),
            RemoveUnit(at) => self.remove_unit(at),
            Unit(at, change) => self.edit_unit(country, at, change),
            Encourage(id, deed) => self.encourage(country, company, id, deed),
            // перерыв после входа — только для игроков сети
            Finance(deal) => self.deal(country, deal, Duration::MAX),
            _ => Err(phrase!("Боту недоступно это действие")),
        };
        self.player = player;
        reply
    }

    /// Решение менеджера: изменения отдела с теми же проверками, что у игрока, все или ни одного.
    pub(crate) fn apply_manager(
        &mut self,
        country: &Country,
        company: CompanyId,
        at: UnitRef,
        actions: Vec<UnitAction>,
    ) -> bool {
        let player = std::mem::replace(&mut self.player, company);
        let before = self.company().unit(at).cloned();
        let mut actions = actions.into_iter();
        let done = actions.all(|a| self.edit_unit(country, at, a).is_ok());
        if !done && let (Some(old), Some(unit)) = (before, self.owner().unit_mut(at)) {
            *unit = old;
        }
        self.player = player;
        done
    }
}

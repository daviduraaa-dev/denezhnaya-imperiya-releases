//! Компания: деньги, персонаж, здания, отделы, склады и грузы в пути.
//! Игровой день считает [`crate::economy`].

use crate::affairs::Affairs;
use crate::buildings::{Building, CompanyStage};
use crate::character::{Stat, Stats};
use crate::config::{BASE_ENERGY, START_CASH};
use crate::country::{CityId, Country, DepositId, FirmId, HaulierId, PlotId};
use crate::economy::Fame;
use crate::finance::{Credit, FreightIncome, MAX_NOTICES, Portfolio, Rental, Vault};
use crate::journal::Journal;
use crate::managers::Managers;
use crate::products::Product;
use crate::research::{Line, Studied};
use crate::spirit::Spirit;
use crate::templates::{Template, TemplateGoods};
use crate::transport::Carrier;
use crate::units::UnitKind;
use di_lang::{Key, Phrase, phrase};

/// Квалификация, с которой открывается отдел.
pub const START_QUALIFICATION: f64 = 50.0;

/// Номер компании — её место в [`crate::World::companies`].
#[derive(
    serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub struct CompanyId(pub u32);

impl CompanyId {
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// Номер здания компании: растёт с каждой постройкой и не используется повторно.
#[derive(
    serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub struct BuildingId(pub u32);

/// Мест для отделов в здании: сетка 3×3.
pub const UNIT_SLOTS: usize = 9;

/// Отдел компании.
#[derive(
    serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
pub struct UnitRef {
    pub building: BuildingId,
    /// Место в здании, `0..UNIT_SLOTS`.
    pub slot: u8,
}

/// Откуда отдел берёт товар.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// Импорт через морской порт.
    Port,
    /// NPC-оптовик.
    Firm(FirmId),
    /// Свой отдел.
    Unit(UnitRef),
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Lot {
    pub amount: f64,
    pub quality: f64,
    /// Среднее поколение партии; есть только у товаров с линией поколений.
    pub generation: Option<f64>,
}

impl Lot {
    /// Добавить партию: качество и поколение усредняются по количеству.
    pub fn mix(&mut self, new: Self) {
        let total = self.amount + new.amount;
        let mean = |a: f64, b: f64| (self.amount * a + new.amount * b) / total;
        let of = |lot: &Self| lot.generation.unwrap_or(0.0);
        let generation = self.generation.or(new.generation);
        *self = Self {
            amount: total,
            quality: mean(self.quality, new.quality),
            generation: generation.map(|_| mean(of(self), of(&new))),
        };
    }
}

/// Склад отдела. Товаров на нём единицы, поэтому это короткий список, а не массив по всем товарам.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Stock(Vec<(Product, Lot)>);

impl Stock {
    pub fn get(&self, product: Product) -> Option<&Lot> {
        let lot = self.0.iter().find(|(p, _)| *p == product);
        lot.map(|(_, lot)| lot)
    }

    /// Партия товара; если её не было — пустая.
    pub fn entry(&mut self, product: Product) -> &mut Lot {
        let i = self.0.iter().position(|(p, _)| *p == product);
        let i = i.unwrap_or_else(|| {
            self.0.push((product, Lot::default()));
            self.0.len() - 1
        });
        &mut self.0[i].1
    }

    pub fn amount(&self, product: Product) -> f64 {
        self.get(product).map_or(0.0, |lot| lot.amount)
    }

    /// Товары, которые хоть раз лежали на складе, в порядке появления.
    pub fn lots(&self) -> &[(Product, Lot)] {
        &self.0
    }

    /// Положить партию.
    pub fn add(&mut self, product: Product, new: Lot) {
        if new.amount > 0.0 {
            self.entry(product).mix(new);
        }
    }

    /// Забрать до `amount` единиц. Нечего брать — пустая партия.
    pub fn take(&mut self, product: Product, amount: f64) -> Lot {
        let lot = self.0.iter_mut().find(|(p, _)| *p == product);
        let Some((_, lot)) = lot.filter(|(_, lot)| lot.amount > 0.0 && amount > 0.0) else {
            return Lot::default();
        };
        let taken = amount.min(lot.amount);
        lot.amount -= taken;
        Lot {
            amount: taken,
            ..*lot
        }
    }
}

/// Продажи одного товара торгового зала за день.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Sale {
    pub product: Product,
    pub sold: f64,
    /// Спрос города на этот товар.
    pub demand: f64,
}

/// Итог последнего рабочего дня отдела.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct UnitReport {
    /// Сделано, привезено или заказано единиц; у рекламы — потрачено $, у исследований — очков.
    pub done: f64,
    /// Продано единиц залом или оптом.
    pub sold: f64,
    /// Продажи зала по товарам.
    pub sales: Vec<Sale>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Unit {
    pub kind: UnitKind,
    pub level: u32,
    /// Основной товар.
    pub product: Option<Product>,
    /// Другие товары той же категории: у закупки и торгового зала.
    pub extra: Vec<Product>,
    pub sources: Vec<Source>,
    pub stock: Stock,
    /// Работников сейчас; сколько нужно — [`UnitKind::workers`].
    pub staff: f64,
    /// Квалификация работников, `0..=100`.
    pub qualification: f64,
    /// Зарплата, $ в месяц; `None` — средняя по городу.
    pub salary: Option<f64>,
    /// Цены торгового зала; без записи товар стоит обычную цену.
    pub prices: Vec<(Product, f64)>,
    /// Бюджет рекламы, $ в день.
    pub budget: f64,
    /// Оптовый сбыт продаёт городу; иначе только хранит и отдаёт своим отделам.
    pub export: bool,
    /// Кто возит грузы этого отдела; `None` — обычная компания города.
    pub carrier: Option<HaulierId>,
    /// Какое поколение выпускать; `None` — самое новое изученное.
    pub generation: Option<u32>,
    /// Линия, которую изучает отдел исследований.
    pub line: Option<Line>,
    /// Износ автопарка: накопленная доля следующей списанной машины.
    pub wear: f64,
    /// Сколько единиц груза автопарк уже взял сегодня.
    pub used: f64,
    /// Условия, на которых автопарк возит чужие грузы.
    pub rental: Rental,
    /// Ставка отдела банка, годовых; `None` — обычная, см. [`Unit::bank_rate`].
    pub rate: Option<f64>,
    /// Быстрая касса `0..=1`: сегодня зал обслужит больше покупателей.
    pub service: f64,
    pub report: UnitReport,
}

impl Unit {
    pub fn new(kind: UnitKind, product: Option<Product>) -> Self {
        Self {
            kind,
            level: 1,
            product,
            extra: Vec::new(),
            sources: Vec::new(),
            stock: Stock::default(),
            staff: 0.0,
            qualification: START_QUALIFICATION,
            salary: None,
            prices: Vec::new(),
            budget: 0.0,
            export: true,
            carrier: None,
            generation: None,
            line: None,
            wear: 0.0,
            used: 0.0,
            rental: Rental::default(),
            rate: None,
            service: 0.0,
            report: UnitReport::default(),
        }
    }

    /// Укомплектованность, `0..=1`.
    pub fn staffing(&self) -> f64 {
        self.kind.staffing(self.level, self.staff)
    }

    /// Цена товара в торговом зале.
    pub fn price(&self, product: Product) -> f64 {
        let set = self.prices.iter().find(|(p, _)| *p == product);
        set.map_or(product.def().base_price, |(_, price)| *price)
    }

    /// Основной товар и дополнительные. Без основного дополнительные не считаются.
    pub fn products(&self) -> impl Iterator<Item = Product> + '_ {
        let extra = self.product.iter().flat_map(|_| &self.extra);
        self.product.iter().chain(extra).copied()
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct OwnedBuilding {
    pub id: BuildingId,
    pub kind: Building,
    pub plot: PlotId,
    /// Номер вида в каталоге здания.
    pub style: u8,
    pub units: [Option<Unit>; UNIT_SLOTS],
    /// Запас леса или месторождения, единиц; у остальных зданий — 0.
    pub reserve: f64,
    /// До какого запаса отрастает лес.
    pub reserve_max: f64,
    /// Этажей у недвижимости.
    pub floors: u32,
    /// Продано квартир.
    pub sold: u32,
    /// Занятых помещений недвижимости.
    pub occupied: f64,
    /// Цена помещения в месяц, $.
    pub rent: f64,
    /// Здание снято с участка и лежит на хранении: не работает и места не занимает.
    pub stored: bool,
    pub estate: EstateReport,
    /// Хранилище и книги банка; у остальных зданий — `None`.
    pub vault: Option<Box<Vault>>,
    /// Рабочий дух; в партию пишется отдельно, см. [`crate::save`].
    #[serde(skip)]
    pub spirit: Spirit,
}

/// Итог последнего дня недвижимости.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct EstateReport {
    /// К скольким занятым помещениям идёт здание.
    pub target: f64,
    /// Сколько помещений нужно городу.
    pub pool: f64,
    /// Сколько их предлагают все здания этого вида в городе.
    pub offered: f64,
    /// Доход за день, $.
    pub income: f64,
}

impl OwnedBuilding {
    pub fn new(id: BuildingId, kind: Building, plot: PlotId) -> Self {
        Self {
            id,
            kind,
            plot,
            style: 0,
            units: [const { None }; UNIT_SLOTS],
            reserve: 0.0,
            reserve_max: 0.0,
            floors: 1,
            sold: 0,
            occupied: 0.0,
            rent: 0.0,
            stored: false,
            estate: EstateReport::default(),
            vault: kind.def().bank.then(Box::default),
            spirit: Spirit::default(),
        }
    }

    /// Открытые отделы и их места.
    pub fn units(&self) -> impl Iterator<Item = (UnitRef, &Unit)> {
        (0..).zip(&self.units).filter_map(|(slot, unit)| {
            let building = self.id;
            Some((UnitRef { building, slot }, unit.as_ref()?))
        })
    }
}

/// Груз в пути между городами.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Shipment {
    pub id: u32,
    pub product: Product,
    pub lot: Lot,
    /// Отдел, который ждёт груз.
    pub to: UnitRef,
    pub from_city: CityId,
    pub to_city: CityId,
    /// Дни компании: отправлен и прибудет.
    pub sent: u32,
    pub arrives: u32,
    pub kind: Carrier,
    pub haulier: HaulierId,
    /// Цена рейса, $.
    pub cost: f64,
    /// Везёт сам игрок: груз ждёт его, а не расписания.
    pub driving: bool,
}

/// Доходы и расходы.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Turnover {
    pub revenue: f64,
    pub cost: f64,
}

/// Закрытый месяц.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Month {
    /// Последний день месяца.
    pub day: u32,
    pub turnover: Turnover,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Company {
    pub name: Phrase,
    pub cash: f64,
    /// Дней прожила компания.
    pub day: u32,
    pub stats: Stats,
    /// Опыт до следующего уровня каждой характеристики.
    pub xp: [f64; Stat::COUNT],
    pub energy: f64,
    pub studied: Studied,
    /// Очки, накопленные на следующий этап линии.
    pub research: [f64; Line::COUNT],
    /// Известность товаров, `0..=100`.
    #[serde(with = "brand_array")]
    pub brand: [f64; Product::COUNT],
    /// Текущий месяц и прошлые, от старых к новым.
    pub turnover: Turnover,
    pub months: Vec<Month>,
    pub shipments: Vec<Shipment>,
    /// Номер последнего рейса.
    pub last_shipment: u32,
    pub fame: Fame,
    pub stage: CompanyStage,
    /// Найденные разведкой месторождения.
    pub discovered: Vec<DepositId>,
    /// Остаток недр снесённых шахт.
    pub reserves: Vec<(DepositId, f64)>,
    /// Здания по возрастанию номеров.
    pub buildings: Vec<OwnedBuilding>,
    pub next_building: u32,
    /// Вклады, кредиты и кредитная история.
    pub credit: Credit,
    pub portfolio: Portfolio,
    /// Доходы от перевозки чужих грузов.
    pub freight: FreightIncome,
    /// Сообщения игроку, которые ещё никто не забрал; см. [`Company::notify`].
    pub notices: Vec<Phrase>,
    /// Дневник для сводок; хранится отдельно от партии.
    #[serde(skip)]
    pub journal: Journal,
    /// Репутация и ивенты; в партию пишутся отдельно, см. [`crate::save`].
    #[serde(skip)]
    pub affairs: Affairs,
    /// Менеджеры, их пределы и журнал; тоже отдельно.
    #[serde(skip)]
    pub managers: Managers,
    /// Хозяин компании не в игре: её дела стоят, как бизнес вышедшего игрока в Roblox.
    /// Не сохраняется: в открытой партии все игроки, кроме хозяина, сначала отсутствуют.
    #[serde(skip)]
    pub away: bool,
}

impl Company {
    /// Новая компания без зданий.
    pub fn new(stage: CompanyStage) -> Self {
        Self {
            name: Phrase::EMPTY,
            cash: START_CASH,
            day: 0,
            stats: Stats::default(),
            xp: [0.0; Stat::COUNT],
            energy: BASE_ENERGY,
            studied: Studied::default(),
            research: [0.0; Line::COUNT],
            brand: [0.0; Product::COUNT],
            turnover: Turnover::default(),
            months: Vec::new(),
            shipments: Vec::new(),
            last_shipment: 0,
            fame: Fame::default(),
            stage,
            discovered: Vec::new(),
            reserves: Vec::new(),
            buildings: Vec::new(),
            next_building: 1,
            credit: Credit::default(),
            portfolio: Portfolio::default(),
            freight: FreightIncome::default(),
            notices: Vec::new(),
            journal: Journal::default(),
            affairs: Affairs::default(),
            managers: Managers::default(),
            away: false,
        }
    }

    /// Сообщение игроку. Хранятся последние [`MAX_NOTICES`].
    pub fn notify(&mut self, text: Phrase) {
        if self.notices.len() >= MAX_NOTICES {
            self.notices.remove(0);
        }
        self.notices.push(text);
    }

    pub fn spend(&mut self, amount: f64) {
        self.cash -= amount;
        self.turnover.cost += amount;
    }

    pub fn earn(&mut self, amount: f64) {
        self.cash += amount;
        self.turnover.revenue += amount;
    }

    /// Сколько единиц по такой цене хватит денег купить.
    pub fn affordable(&self, price: f64) -> f64 {
        if price <= 0.0 {
            f64::INFINITY
        } else {
            (self.cash.max(0.0) / price).floor()
        }
    }

    /// Сколько товара уже едет к отделу.
    pub fn in_transit(&self, to: UnitRef, product: Product) -> f64 {
        let coming = self.shipments.iter();
        let coming = coming.filter(|s| s.to == to && s.product == product);
        coming.fold(0.0, |sum, s| sum + s.lot.amount)
    }

    /// Знает ли компания о месторождении: оно открыто от природы или найдено её разведкой.
    pub fn knows(&self, country: &Country, id: DepositId) -> bool {
        !country.deposit(id).hidden || self.discovered.contains(&id)
    }

    /// Сколько руды достанется новой шахте: весь запас или остаток после своей снесённой.
    pub fn reserve_of(&self, country: &Country, id: DepositId) -> f64 {
        let left = self.reserves.iter().find(|(key, _)| *key == id);
        left.map_or(country.deposit(id).reserve, |(_, n)| *n)
    }

    /// Разведку открывает стоящая «Академия наук о жизни». Вид здания у неё общий с «Техническим
    /// университетом», поэтому признак — лаборатории всех отраслей из её шаблона.
    pub fn prospecting_open(&self) -> Result<(), Phrase> {
        let life = Template::by_key("academy_life").ok_or(Key("Нет такого шаблона"))?;
        let studies = |b: &OwnedBuilding, goods: TemplateGoods| {
            let TemplateGoods::Study(industry) = goods else {
                return false;
            };
            let mut lines = b.units.iter().flatten().filter_map(|u| u.line);
            lines.any(|line| line.def().industry == Some(industry))
        };
        let open = self.buildings.iter().any(|b| {
            let academy = b.kind == life.building && !b.stored;
            academy && life.units.iter().all(|spec| studies(b, spec.goods))
        });
        if open {
            return Ok(());
        }
        Err(phrase!(
            "Нужна «{life}» — частная академия с лабораториями сельского хозяйства, пищевой и лёгкой промышленности и фармацевтики. Постройте её по шаблону на карте",
            life = life.name
        ))
    }

    pub fn building(&self, id: BuildingId) -> Option<&OwnedBuilding> {
        let found = self.buildings.binary_search_by_key(&id, |b| b.id);
        found.ok().map(|i| &self.buildings[i])
    }

    pub fn building_mut(&mut self, id: BuildingId) -> Option<&mut OwnedBuilding> {
        let found = self.buildings.binary_search_by_key(&id, |b| b.id);
        found.ok().map(|i| &mut self.buildings[i])
    }

    pub fn unit(&self, at: UnitRef) -> Option<&Unit> {
        let building = self.building(at.building)?;
        building.units.get(usize::from(at.slot))?.as_ref()
    }

    pub fn unit_mut(&mut self, at: UnitRef) -> Option<&mut Unit> {
        let building = self.building_mut(at.building)?;
        building.units.get_mut(usize::from(at.slot))?.as_mut()
    }
}

// Serde поддерживает фиксированные массивы лишь до 32 элементов.
mod brand_array {
    use super::Product;
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

    pub fn serialize<S: Serializer>(
        values: &[f64; Product::COUNT],
        s: S,
    ) -> Result<S::Ok, S::Error> {
        values.as_slice().serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[f64; Product::COUNT], D::Error> {
        Vec::<f64>::deserialize(d)?
            .try_into()
            // без перевода: ошибка чтения партии
            .map_err(|_| D::Error::custom("Неверное число товаров"))
    }
}

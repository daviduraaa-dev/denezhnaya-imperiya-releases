//! Рабочий день одной компании: зарплаты, закупка, производство, опт, реклама и исследования.
//!
//! Компания меняет только себя; страну, города и NPC-фирмы она читает, а взятое со складов
//! NPC записывает в [`Trade`]. Поэтому компании можно считать одновременно.

use super::cities::Cities;
use super::firms::{Firms, lot_generation};
use crate::buildings::{Building, Property};
use crate::character::Stat;
use crate::company::{
    BuildingId, Company, CompanyId, Lot, OwnedBuilding, Shipment, Source, Unit, UnitRef,
};
use crate::config::{
    BASE_QUALITY, BRAND_PER_DOLLAR, ENERGY_REGEN, FLEET_FUEL_DAYS, FLEET_WEAR, FOREST_REGROW,
    MAX_SHIPMENTS, PORT_QUALITY, QUAL_DRIFT, STOCK_DAYS, WHOLESALE_RATE,
};
use crate::country::{CityId, Country, Fare, FirmId, Haulier, HaulierId, PlotId, Site};
use crate::finance::{BankOffer, BankTown, OpenFleets, Trip};
use crate::market::wholesale_price;
use crate::products::Product;
use crate::research::{self, Line, generation_effects, generation_line, npc_generation};
use crate::rules::{
    crop_yield, haulier_for, market_rent, port_price, property_location, property_space,
    rent_acceptance, travel_days, trip_cost, warehouse_mul, wood_of,
};
use crate::units::{UnitKind, qualification_target, work_quality};

/// Мир, каким его видит компания в течение дня.
#[derive(Clone, Copy)]
pub(super) struct Today<'a> {
    pub country: &'a Country,
    pub cities: &'a Cities,
    pub firms: &'a Firms,
    /// Открытые частные банки.
    pub banks: &'a [BankOffer],
    /// Транспортные компании, открытые для найма.
    pub hired: &'a OpenFleets,
}

/// Покупки у NPC-фирм за день. `offer` — место в [`Firms::offers`].
#[derive(Debug, Default)]
pub(super) struct Trade {
    /// Что осталось на складах, с которых уже брали.
    left: Vec<(usize, f64)>,
    /// Что взято, по порядку.
    pub taken: Vec<(usize, f64)>,
    /// Сколько груза уже взяли нанятые автопарки: место в [`OpenFleets`] и единицы.
    rented: Vec<(usize, f64)>,
}

impl Trade {
    fn stock(&self, firms: &Firms, offer: usize) -> f64 {
        let touched = self.left.iter().find(|(i, _)| *i == offer);
        touched.map_or(firms.offers[offer].stock, |(_, left)| *left)
    }

    fn take(&mut self, firms: &Firms, offer: usize, amount: f64) {
        let left = self.stock(firms, offer) - amount;
        match self.left.iter_mut().find(|(i, _)| *i == offer) {
            Some((_, old)) => *old = left,
            None => self.left.push((offer, left)),
        }
        self.taken.push((offer, amount));
    }

    /// Занять машины нанятого автопарка. `false` — сегодня столько не увезёт.
    fn rent(&mut self, fleets: &OpenFleets, fleet: usize, load: f64) -> bool {
        let i = self.rented.iter().position(|(f, _)| *f == fleet);
        let busy = i.map_or(0.0, |i| self.rented[i].1);
        if busy + load > fleets.free[fleet] {
            return false;
        }
        match i {
            Some(i) => self.rented[i].1 += load,
            None => self.rented.push((fleet, load)),
        }
        true
    }
}

/// Товар торгового зала на рынке города.
#[derive(Clone, Copy, Debug)]
pub(super) struct Counter {
    pub unit: UnitRef,
    pub product: Product,
    pub city: CityId,
    pub plot: PlotId,
    /// Поток покупателей района.
    pub traffic: f64,
    /// Какая часть мощности зала досталась товару.
    pub share: f64,
}

/// Здание недвижимости на рынке города.
#[derive(Clone, Copy, Debug)]
pub(super) struct Estate {
    pub building: BuildingId,
    pub kind: Property,
    pub city: CityId,
    pub plot: PlotId,
    /// В проданных квартирах уже живут.
    pub sold: f64,
    /// Сколько помещений заняли бы при неограниченном спросе.
    pub desired: f64,
}

/// Что компания вынесла на общий рынок за день.
#[derive(Debug, Default)]
pub(super) struct Results {
    pub counters: Vec<Counter>,
    pub estates: Vec<Estate>,
    /// Изученные сегодня этапы.
    pub discoveries: Vec<(Line, u32)>,
    /// Рейсы нанятых автопарков.
    pub trips: Vec<Trip>,
}

pub(super) struct Shift<'a> {
    pub today: Today<'a>,
    pub id: CompanyId,
    pub company: &'a mut Company,
    pub trade: &'a mut Trade,
    pub results: Results,
}

impl<'a> Shift<'a> {
    pub fn new(
        today: Today<'a>,
        id: CompanyId,
        company: &'a mut Company,
        trade: &'a mut Trade,
    ) -> Self {
        Self {
            today,
            id,
            company,
            trade,
            results: Results::default(),
        }
    }

    /// Весь день компании. Люди на сегодня уже наняты: [`Cities::staff`].
    pub fn run(mut self) -> Results {
        if self.company.away {
            return self.results;
        }
        self.company.day += 1;
        self.deliver();
        let rested = self.company.energy + ENERGY_REGEN;
        self.company.energy = rested.min(self.company.stats.max_energy());
        for i in 0..self.company.buildings.len() {
            if !self.company.buildings[i].stored {
                self.open(i);
            }
        }
        let working = self.company.buildings.iter().filter(|b| !b.stored);
        let units = working.flat_map(|b| b.units().map(|(at, _)| (b.plot, b.kind, at)));
        for (plot, kind, at) in units.collect::<Vec<_>>() {
            if let Some(product) = self.unit(at).product {
                if let Some(site) = self.today.country.site(plot) {
                    self.produce(&site, at, product);
                }
            } else if let (UnitKind::Research, Some(line)) =
                (self.unit(at).kind, self.unit(at).line)
            {
                self.study(at, line, kind.def().research_mul);
            }
        }
        self.results
    }

    /// Отдел, который точно есть: ссылка получена обходом зданий или проверена.
    fn unit(&self, at: UnitRef) -> &Unit {
        self.company.unit(at).expect("отдел существует")
    }

    fn building(&self, id: BuildingId) -> &OwnedBuilding {
        self.company.building(id).expect("здание существует")
    }

    fn unit_mut(&mut self, at: UnitRef) -> &mut Unit {
        self.company.unit_mut(at).expect("отдел существует")
    }

    fn building_mut(&mut self, id: BuildingId) -> &mut OwnedBuilding {
        self.company.building_mut(id).expect("здание существует")
    }

    /// Утро здания: содержание, зарплаты, обучение.
    fn open(&mut self, i: usize) {
        let building = &self.company.buildings[i];
        let def = building.kind.def();
        let Some(site) = self.today.country.site(building.plot) else {
            return;
        };
        if let Some(kind) = def.property {
            self.results.estates.push(estate(building, kind, &site));
        }
        let id = building.id;
        let upkeep = def.upkeep * self.today.cities.fees(site.city_id);
        self.company.spend_at(id, upkeep);
        let city = self.today.cities.get(site.city_id);
        let strike = self.company.buildings[i].spirit.strike > 0;
        for slot in 0..self.company.buildings[i].units.len() {
            let Some(unit) = &mut self.company.buildings[i].units[slot] else {
                continue;
            };
            unit.used = 0.0;
            if unit.kind.workers(unit.level) > 0 {
                let salary = unit.salary.unwrap_or(city.wage);
                unit.qualification =
                    drift(unit.qualification, salary, city.wage, city.learn_rate());
                // бастующим не платят
                let pay = if strike {
                    0.0
                } else {
                    unit.staff * salary / 30.0
                };
                self.company.spend_at(id, pay);
            }
        }
        let town = BankTown {
            id: site.city_id,
            state: city,
            price_index: site.city.price_index,
            firms: site.city.firms.len(),
            banks: self.today.banks,
        };
        self.company.run_bank(self.id, i, town);
        let building = &mut self.company.buildings[i];
        if building.kind == Building::Forestry {
            building.reserve = (building.reserve + FOREST_REGROW).min(building.reserve_max);
        }
    }

    /// Прибывшие грузы — на склады отделов. Груз, который везёт сам игрок, ждёт его.
    fn deliver(&mut self) {
        let day = self.company.day;
        let due = |s: &mut Shipment| !s.driving && s.arrives <= day;
        for shipment in self
            .company
            .shipments
            .extract_if(.., due)
            .collect::<Vec<_>>()
        {
            if let Some(unit) = self.company.unit_mut(shipment.to) {
                unit.stock.add(shipment.product, shipment.lot);
            }
        }
    }

    fn capacity(&self, at: UnitRef) -> f64 {
        let (unit, company) = (self.unit(at), &self.company);
        unit.kind.effective_capacity(
            unit.level,
            unit.product,
            self.building(at.building).effort(unit),
            &company.stats,
            &company.studied,
        )
    }

    fn quality(&self, at: UnitRef) -> f64 {
        let unit = self.unit(at);
        let studied = &self.company.studied;
        work_quality(unit.product, unit.qualification, unit.staffing(), studied)
    }

    fn in_stock(&self, at: UnitRef, product: Product) -> f64 {
        self.unit(at).stock.amount(product)
    }

    fn produce(&mut self, site: &Site, at: UnitRef, product: Product) {
        let cap = self.capacity(at);
        let (unit, city) = (self.unit(at), site.city_id);
        let kind = unit.kind;
        // склад опта растёт с квалификацией
        let limit = match kind {
            UnitKind::Sales => cap * STOCK_DAYS * warehouse_mul(unit.qualification),
            _ => cap * STOCK_DAYS,
        };
        let room = (limit - unit.stock.amount(product)).max(0.0);
        let done = match kind {
            UnitKind::Crop | UnitKind::Livestock | UnitKind::Quarrying => {
                let n = (cap * crop_yield(product, site.plot)).floor().min(room);
                self.harvest(at, product, n);
                n
            }
            UnitKind::Mining | UnitKind::Logging => self.extract(site, at, product, cap.min(room)),
            UnitKind::Purchase | UnitKind::Retail => self.stock_up(at, cap, limit, city),
            UnitKind::Sales => {
                let want = cap.min(room - self.company.in_transit(at, product));
                self.pull(at, product, want, city)
            }
            UnitKind::Fleet => self.maintain_fleet(at, product, cap, room, city),
            UnitKind::Manufacture => self.manufacture(at, product, cap.min(room), 0.0, city),
            UnitKind::Advertise => self.advertise(at, product),
            _ => self.unit(at).report.done,
        };
        let unit = self.unit_mut(at);
        unit.report.done = done;
        match kind {
            UnitKind::Sales if unit.export => {
                let sold = self.wholesale(at, product, cap, city);
                self.unit_mut(at).report.sold = sold;
            }
            UnitKind::Sales => unit.report.sold = 0.0,
            UnitKind::Retail => {
                unit.report.sold = 0.0;
                unit.report.sales.clear();
                // бонус кассы действует один день
                let service = 1.0 + 0.3 * std::mem::take(&mut unit.service);
                let products: Vec<_> = unit.products().collect();
                let share = service / products.len() as f64;
                let counters = products.into_iter().map(|product| Counter {
                    unit: at,
                    product,
                    city,
                    plot: site.id,
                    traffic: site.plot.zone.def().traffic,
                    share,
                });
                self.results.counters.extend(counters);
            }
            _ => {}
        }
    }

    /// Урожай, животноводство или карьер: товар ниоткуда не берётся.
    pub(super) fn harvest(&mut self, at: UnitRef, product: Product, n: f64) {
        let lot = Lot {
            amount: n,
            quality: self.quality(at),
            generation: None,
        };
        self.unit_mut(at).stock.add(product, lot);
        self.company.goods_at(at.building, product).mined += n;
        self.technology_cost(at, product, n, 0.0);
    }

    /// Добыча из недр или леса: не больше запаса участка, у месторождения есть богатство.
    pub(super) fn extract(&mut self, site: &Site, at: UnitRef, product: Product, n: f64) -> f64 {
        let logging = self.unit(at).kind == UnitKind::Logging;
        let richness = if logging {
            1.0
        } else {
            let deposit = site.plot.deposit;
            deposit.map_or(0.0, |id| self.today.country.deposit(id).richness)
        };
        let building = self.building_mut(at.building);
        let n = (n * richness).floor().min(building.reserve.floor());
        if n <= 0.0 {
            return 0.0;
        }
        building.reserve -= n;
        // ценная порода — качественнее древесина
        let bonus = if logging {
            wood_of(site.plot).def().bonus
        } else {
            0.0
        };
        let lot = Lot {
            amount: n,
            quality: (self.quality(at) + bonus).min(100.0),
            generation: None,
        };
        self.unit_mut(at).stock.add(product, lot);
        self.company.goods_at(at.building, product).mined += n;
        self.technology_cost(at, product, n, 0.0);
        n
    }

    /// Закупка и торговый зал: мощность и склад делятся между товарами поровну.
    fn stock_up(&mut self, at: UnitRef, cap: f64, limit: f64, city: CityId) -> f64 {
        let products: Vec<_> = self.unit(at).products().collect();
        let count = products.len() as f64;
        let (share, shelf) = ((cap / count).floor(), (limit / count).floor());
        let mut done = 0.0;
        for product in products {
            let coming = self.company.in_transit(at, product);
            let free = (shelf - self.in_stock(at, product) - coming).max(0.0);
            done += self.pull(at, product, share.min(free), city);
        }
        done
    }

    /// Автопарк: машины изнашиваются и докупаются, бензин — запас на несколько дней.
    fn maintain_fleet(
        &mut self,
        at: UnitRef,
        product: Product,
        cap: f64,
        room: f64,
        city: CityId,
    ) -> f64 {
        let unit = self.unit_mut(at);
        unit.wear += unit.stock.amount(product) * FLEET_WEAR;
        if unit.wear >= 1.0 {
            let worn = unit.wear.floor();
            unit.stock.take(product, worn);
            unit.wear -= worn;
        }
        let want = cap.min(room - self.company.in_transit(at, product));
        let done = self.pull(at, product, want, city);
        let need = self.in_stock(at, product) * FLEET_FUEL_DAYS
            - self.in_stock(at, Product::Fuel)
            - self.company.in_transit(at, Product::Fuel);
        if need > 0.0 {
            self.pull(at, Product::Fuel, need, city);
        }
        done
    }

    /// Произвести до `n` единиц по рецепту, подтягивая сырьё. Возвращает, сколько сделано.
    pub(super) fn manufacture(
        &mut self,
        at: UnitRef,
        product: Product,
        mut n: f64,
        quality_bonus: f64,
        city: CityId,
    ) -> f64 {
        let recipe = product.def().recipe;
        for &(input, per_unit) in recipe {
            let coming = self.company.in_transit(at, input);
            let need = n * per_unit - self.in_stock(at, input) - coming;
            if need > 0.0 {
                self.pull(at, input, need, city);
            }
            n = n.min((self.in_stock(at, input) / per_unit).floor());
        }
        if n <= 0.0 {
            return 0.0;
        }
        let (mut sum, mut count) = (0.0, 0.0);
        for &(input, per_unit) in recipe {
            let lot = self.unit_mut(at).stock.take(input, n * per_unit);
            sum += lot.quality * lot.amount;
            count += lot.amount;
        }
        // качество: половина — сырьё, половина — работа отдела (квалификация, технологии, штат)
        let inputs = if count > 0.0 {
            sum / count
        } else {
            BASE_QUALITY
        };
        let newest = self.company.studied.newest_generation(product);
        let chosen = self.unit(at).generation.unwrap_or(newest).min(newest);
        let generation = f64::from(chosen);
        let quality = 0.5 * inputs
            + 0.5 * self.quality(at)
            + quality_bonus
            + generation_effects(product, generation).quality;
        let lot = Lot {
            amount: n,
            quality: quality.min(100.0),
            generation: generation_line(product).map(|_| generation),
        };
        self.unit_mut(at).stock.add(product, lot);
        self.company.goods_at(at.building, product).made += n;
        self.technology_cost(at, product, n, generation);
        n
    }

    /// Затраты от технологий и поколения: бензопила и новинка дороже, конвейер дешевле. База —
    /// сырьё по рецепту, у добычи — половина цены товара; разница списывается или экономится.
    fn technology_cost(&mut self, at: UnitRef, product: Product, n: f64, generation: f64) {
        if n <= 0.0 {
            return;
        }
        let technology = research::production(&self.company.studied, Some(product)).cost;
        let mul = technology * generation_effects(product, generation).cost;
        if (mul - 1.0).abs() < 1e-3 {
            return;
        }
        let def = product.def();
        let inputs = def.recipe.iter().map(|(p, qty)| p.def().base_price * qty);
        let mut value = inputs.fold(0.0, |sum, cost| sum + cost);
        if value <= 0.0 {
            value = def.base_price * 0.5;
        }
        self.company.spend_at(at.building, n * value * (mul - 1.0));
    }

    fn advertise(&mut self, at: UnitRef, product: Product) -> f64 {
        let budget = self.unit(at).budget.min(self.company.cash.max(0.0));
        if budget > 0.0 {
            self.company.spend_at(at.building, budget);
            let brand = &mut self.company.brand[product.index()];
            *brand = (*brand + budget * BRAND_PER_DOLLAR).min(100.0);
        }
        budget
    }

    /// Продать со склада городу по оптовой цене.
    pub(super) fn wholesale(&mut self, at: UnitRef, product: Product, n: f64, city: CityId) -> f64 {
        let lot = self.unit_mut(at).stock.take(product, n);
        let generation = generation_effects(product, lot.generation.unwrap_or(0.0));
        let base = product.def().base_price * generation.price;
        let stats = &self.company.stats;
        let price = wholesale_price(base, lot.quality, WHOLESALE_RATE)
            * self.today.country.city(city).price_index
            * stats.bonus(Stat::Charisma, 0.005)
            * stats.bonus(Stat::Trade, 0.005)
            * self.company.affairs.wholesale()
            * self.today.cities.orders(city, product);
        let money = lot.amount * price;
        self.company.earn_at(at.building, money);
        let goods = self.company.goods_at(at.building, product);
        goods.sold += lot.amount;
        goods.earned += money;
        lot.amount
    }

    /// Очки исследований за день: работники × (0.5 + квалификация / 100); идут в следующий этап.
    fn study(&mut self, at: UnitRef, line: Line, mul: f64) {
        let mul = mul * self.building(at.building).spirit.pace();
        let unit = self.unit_mut(at);
        let points = unit.staff * (0.5 + unit.qualification / 100.0) * mul;
        unit.report.done = (points * 10.0).floor() / 10.0;
        let mut stage = self.company.studied.get(line);
        if stage >= line.stage_count() {
            return;
        }
        let mut saved = self.company.research[line.index()] + points;
        while stage < line.stage_count() && saved >= line.stage_cost(stage + 1) {
            saved -= line.stage_cost(stage + 1);
            stage += 1;
            self.results.discoveries.push((line, stage));
        }
        self.company.studied.set(line, stage);
        let full = stage >= line.stage_count();
        self.company.research[line.index()] = if full { 0.0 } else { saved };
    }

    /// Взять товар у поставщиков отдела по порядку: свои отделы, NPC-фирмы, порт.
    /// Из другого города он едет несколько дней. Возвращает, сколько взято или отправлено.
    pub(super) fn pull(&mut self, to: UnitRef, product: Product, want: f64, city: CityId) -> f64 {
        let mut got = 0.0;
        for i in 0..self.unit(to).sources.len() {
            if got >= want {
                break;
            }
            let left = want - got;
            got += match self.unit(to).sources[i] {
                Source::Port => self.import(to, product, left, city),
                Source::Firm(firm) => self.buy(to, firm, product, left, city),
                Source::Unit(from) => self.move_stock(to, from, product, left, city),
            };
        }
        got
    }

    /// Импорт через ближайший порт: есть всегда, доставка в цене.
    fn import(&mut self, to: UnitRef, product: Product, want: f64, city: CityId) -> f64 {
        let country = self.today.country;
        let generation = npc_generation(product, f64::from(self.today.cities.day), 0);
        let price = port_price(country, self.company, product, self.today.cities.day, city);
        let n = want.min(self.company.affordable(price));
        if n > 0.0 {
            let lot = Lot {
                amount: n,
                quality: PORT_QUALITY,
                generation: lot_generation(product, generation),
            };
            self.unit_mut(to).stock.add(product, lot);
            self.pay_goods(to, product, n, n * price);
        }
        n.max(0.0)
    }

    /// Заплатить за купленный товар вместе с доставкой.
    fn pay_goods(&mut self, to: UnitRef, product: Product, n: f64, money: f64) {
        self.company.spend_at(to.building, money);
        let goods = self.company.goods_at(to.building, product);
        goods.bought += n;
        goods.paid += money;
    }

    fn buy(&mut self, to: UnitRef, firm: FirmId, product: Product, want: f64, city: CityId) -> f64 {
        let Today { country, firms, .. } = self.today;
        let Some(index) = firms.offer_index(firm, product) else {
            return 0.0;
        };
        let (offer, from) = (&firms.offers[index], country.firm(firm).city);
        let chosen = self.unit(to).carrier;
        let usual = (from != city).then(|| self.haulier(chosen, city));
        let delivery = usual.map_or(0.0, |h| unit_cost(country, &h, product, want, from, city));
        let price = offer.price.now;
        let n = want
            .min(self.trade.stock(firms, index).floor())
            .min(self.company.affordable(price + delivery));
        if n <= 0.0 {
            return 0.0;
        }
        let lot = Lot {
            amount: n,
            quality: offer.quality,
            generation: lot_generation(product, offer.price.generation),
        };
        self.trade.take(firms, index, n);
        if let Some(usual) = usual {
            let haulier = self.hire(usual, n, from, city, city);
            let trip = trip_cost(country, &haulier, product, n, from, city);
            self.pay_goods(to, product, n, n * price + trip);
            self.book(&haulier, product, n, (from, city), trip);
            self.ship(to, product, lot, (from, city), &haulier, 1.0, trip);
        } else {
            self.pay_goods(to, product, n, n * price);
            self.unit_mut(to).stock.add(product, lot);
        }
        n
    }

    /// Со склада своего отдела: в том же городе — сразу, иначе рейсом.
    fn move_stock(
        &mut self,
        to: UnitRef,
        from: UnitRef,
        product: Product,
        want: f64,
        city: CityId,
    ) -> f64 {
        let country = self.today.country;
        let building = self.company.building(from.building);
        let Some(origin) = building
            // бастующие ничего не отгружают
            .filter(|b| !b.stored && b.spirit.strike == 0)
            .and_then(|b| country.city_of(b.plot))
        else {
            return 0.0;
        };
        let Some(supplier) = self.company.unit(from) else {
            return 0.0;
        };
        if origin == city {
            let lot = self.unit_mut(from).stock.take(product, want);
            self.unit_mut(to).stock.add(product, lot);
            self.company
                .hand_over(from.building, to.building, product, lot.amount);
            return lot.amount;
        }
        // со склада оптового сбыта — его перевозчиком и с его бонусом скорости
        let warehouse = supplier.kind == UnitKind::Sales;
        let speed = if warehouse {
            warehouse_mul(supplier.qualification)
        } else {
            1.0
        };
        let (chosen, base) = match supplier.carrier {
            Some(carrier) if warehouse => (Some(carrier), origin),
            _ => (self.unit(to).carrier, city),
        };
        let stock = want.min(supplier.stock.amount(product));
        let usual = self.haulier(chosen, base);
        let delivery = unit_cost(country, &usual, product, stock, origin, city);
        let n = stock.min(self.company.affordable(delivery));
        if n <= 0.0 {
            return 0.0;
        }
        let haulier = self.hire(usual, n, origin, city, base);
        let lot = self.unit_mut(from).stock.take(product, n);
        let trip = trip_cost(country, &haulier, product, lot.amount, origin, city);
        if trip > 0.0 {
            self.company.spend_at(to.building, trip);
        }
        self.book(&haulier, product, lot.amount, (origin, city), trip);
        self.company
            .hand_over(from.building, to.building, product, lot.amount);
        self.ship(to, product, lot, (origin, city), &haulier, speed, trip);
        lot.amount
    }

    fn haulier(&self, chosen: Option<HaulierId>, city: CityId) -> Haulier {
        let Today { country, hired, .. } = self.today;
        haulier_for(country, self.company, &hired.hauliers, chosen, city)
    }

    /// Кто повезёт партию на самом деле: не хватает машин — первая компания города `base`.
    fn hire(&mut self, usual: Haulier, n: f64, from: CityId, to: CityId, base: CityId) -> Haulier {
        let ready = match usual.fare {
            Fare::Share(_) => true,
            Fare::Own => self.use_fleet(&usual, n, from, to),
            Fare::Tariff { .. } => {
                let fleets = self.today.hired;
                let fleet = fleets.hauliers.iter().position(|h| h.id == usual.id);
                fleet.is_some_and(|fleet| self.trade.rent(fleets, fleet, n))
            }
        };
        if ready {
            usual
        } else {
            self.haulier(None, base)
        }
    }

    /// Запомнить рейс нанятого автопарка: вечером его владелец получит деньги.
    fn book(
        &mut self,
        haulier: &Haulier,
        product: Product,
        load: f64,
        way: (CityId, CityId),
        cost: f64,
    ) {
        let HaulierId::Hired { owner, unit: fleet } = haulier.id else {
            return;
        };
        self.results.trips.push(Trip {
            owner,
            fleet,
            load,
            cost,
            kg: load * product.def().kg,
            fuel: trip_fuel(self.today.country, haulier, load, way),
        });
    }

    /// Свой автопарк берёт груз, если на сегодня хватает машин и бензина.
    fn use_fleet(&mut self, haulier: &Haulier, n: f64, from: CityId, to: CityId) -> bool {
        let HaulierId::Own(at) = haulier.id else {
            return false;
        };
        let fuel = trip_fuel(self.today.country, haulier, n, (from, to));
        if self
            .company
            .building(at.building)
            .is_none_or(|b| b.spirit.idle())
        {
            return false;
        }
        let Some(unit) = self.company.unit_mut(at) else {
            return false;
        };
        let Some(product) = unit.product else {
            return false;
        };
        let fits = unit.used + n <= unit.stock.amount(product) * haulier.kind.def().cap;
        if !fits || unit.stock.amount(Product::Fuel) < fuel {
            return false;
        }
        unit.stock.take(Product::Fuel, fuel);
        unit.used += n;
        true
    }

    /// Отправить груз рейсом: на склад отдела он попадёт через несколько дней.
    #[expect(clippy::too_many_arguments, reason = "поля одного рейса")]
    fn ship(
        &mut self,
        to: UnitRef,
        product: Product,
        lot: Lot,
        (from_city, to_city): (CityId, CityId),
        haulier: &Haulier,
        speed: f64,
        cost: f64,
    ) {
        if self.company.shipments.len() >= MAX_SHIPMENTS {
            // некуда записать рейс — доставляем сразу
            self.unit_mut(to).stock.add(product, lot);
            return;
        }
        let sent = self.company.day;
        let arrives = sent + travel_days(self.today.country, from_city, to_city, haulier, speed);
        // тот же товар тем же рейсом в тот же день — одна машина или состав
        let same = self.company.shipments.iter_mut().find(|s| {
            s.product == product
                && s.to == to
                && s.arrives == arrives
                && s.haulier == haulier.id
                && s.from_city == from_city
                && !s.driving
        });
        if let Some(shipment) = same {
            shipment.lot.mix(lot);
            shipment.cost += cost;
            return;
        }
        self.company.last_shipment += 1;
        self.company.shipments.push(Shipment {
            id: self.company.last_shipment,
            product,
            lot,
            to,
            from_city,
            to_city,
            sent,
            arrives,
            kind: haulier.kind,
            haulier: haulier.id,
            cost,
            driving: false,
        });
    }
}

/// Бензин на рейс: на каждую машину по единице за 600 стадов пути.
fn trip_fuel(country: &Country, haulier: &Haulier, n: f64, (from, to): (CityId, CityId)) -> f64 {
    let cars = (n / haulier.kind.def().cap).ceil();
    cars * (country.distance(from, to) / 600.0).ceil().max(1.0)
}

/// Цена перевозки единицы при партии `n`: чтобы посчитать, на сколько хватит денег.
fn unit_cost(
    country: &Country,
    haulier: &Haulier,
    product: Product,
    n: f64,
    from: CityId,
    to: CityId,
) -> f64 {
    let n = n.max(1.0);
    trip_cost(country, haulier, product, n, from, to) / n
}

/// Квалификация за день тянется к цели, которую задаёт зарплата. Рост быстрее в городе
/// с опытными работниками (`learn_rate`), потеря — как обычно.
pub fn drift(qualification: f64, salary: f64, average: f64, learn_rate: f64) -> f64 {
    let gap = qualification_target(salary, average) - qualification;
    let rate = if gap > 0.0 { learn_rate } else { 1.0 };
    qualification + gap * QUAL_DRIFT * rate
}

/// Сколько жильцов, арендаторов или пациентов здание привлекло бы само по себе.
fn estate(building: &OwnedBuilding, kind: Property, site: &Site) -> Estate {
    let sold = f64::from(building.sold);
    let free = f64::from(property_space(kind, building.floors)) - sold;
    let willing = rent_acceptance(building.rent, market_rent(kind, site));
    Estate {
        building: building.id,
        kind,
        city: site.city_id,
        plot: building.plot,
        sold,
        desired: free * (willing * property_location(kind, site)).min(1.0),
    }
}

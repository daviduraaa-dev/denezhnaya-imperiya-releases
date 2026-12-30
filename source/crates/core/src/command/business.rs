//! Стройка, недвижимость, отделы. Сначала проверяем весь план, затем списываем деньги и материалы.

use super::{Game, Reply};
use crate::company::{OwnedBuilding, UNIT_SLOTS};
use crate::config::*;
use crate::country::HaulierId;
use crate::finance::TariffPart;
use crate::research::{LineKind, generation_line};
use crate::templates::{Template, TemplateGoods};
use crate::{
    Building, BuildingId, CityId, Country, FirmId, Line, PlotId, Product, Property, Source, Unit,
    UnitKind, UnitRef, rules,
};
use di_lang::{Key, Phrase, phrase};

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum UnitAction {
    Upgrade,
    Product(Product),
    Extra(usize, Option<Product>),
    AddSource(Source),
    ClearSources,
    Carrier(HaulierId),
    OpenFleet(bool),
    Tariff(TariffPart, f64),
    Price(Product, f64),
    Budget(f64),
    Salary(Option<f64>),
    Research(Line),
    Generation(u32),
    Export(bool),
}

impl Building {
    /// Порядок и число доступных видов из by_building проверяет тест каталога игры.
    pub fn style_count(self) -> u8 {
        use Building::*;
        match self {
            Housing | Office => 112,
            Mall => 12,
            Farm | Forestry | Mine | Quarry | Factory | CarPlant => 9,
            Academy => 4,
            Store | Pharmacy | GasStation | CarShop | Logistics => 3,
            Bank | Clinic | OilWell | FoodPlant | Dairy | MeatPlant | Confectionery | Drinks
            | Petrochem | TechPlant => 6,
        }
    }
    pub(super) fn check_style(self, style: u8) -> Result<(), Phrase> {
        if style >= self.style_count() {
            return Err(phrase!("Этот вид не подходит зданию"));
        }
        Ok(())
    }
}

impl Game {
    fn suppliers(&self, country: &Country, city: CityId, product: Product) -> Vec<Source> {
        let mut list = Vec::new();
        for (i, f) in country.firms.iter().enumerate() {
            let id = FirmId(i as u16);
            let firms = &self.world.firms;
            if let Some(index) = firms.offer_index(id, product) {
                let price = firms.offers[index].price.now
                    + rules::transport_cost(country, product, f.city, city);
                list.push((price, id));
            }
        }
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut sources: Vec<_> = list
            .into_iter()
            .take(MAX_SOURCES - 1)
            .map(|(_, id)| Source::Firm(id))
            .collect();
        sources.push(Source::Port);
        sources
    }

    pub(super) fn build(
        &mut self,
        country: &Country,
        plot: PlotId,
        kind: Building,
        template: Option<&Template>,
        style: u8,
    ) -> Reply {
        rules::can_build(country, self.company(), plot, kind).map_err(|e| e.message(country))?;
        kind.check_style(style)?;
        if self
            .world
            .companies
            .iter()
            .any(|c| c.buildings.iter().any(|b| b.plot == plot && !b.stored))
        {
            return Err(phrase!("Участок занят другой компанией"));
        }
        let site = country.site(plot).ok_or(Key("Участок не найден"))?;
        let c = self.company();
        let first_free = c.buildings.last().map_or(1, |b| b.id.0.saturating_add(1));
        let id = BuildingId(c.next_building.max(first_free));
        let next = id.0.checked_add(1).ok_or(Key("Лимит зданий"))?;
        let mut b = OwnedBuilding::new(id, kind, plot);
        b.style = style;
        let mut cost = kind.def().cost + site.plot.price;
        if matches!(kind, Building::Mine | Building::OilWell) {
            let d = site.plot.deposit.ok_or(Key("Нет месторождения"))?;
            b.reserve = self.company().reserve_of(country, d);
        } else if kind == Building::Forestry {
            b.reserve = FOREST_RESERVE;
            b.reserve_max = FOREST_RESERVE;
        }
        let materials = kind.def().property.map(|property| {
            b.rent = rules::market_rent(property, &site);
            rules::materials_plan(country, self.company(), property, site.city_id, 1)
        });
        if let Some(plan) = &materials {
            cost += plan.cost;
        }
        if let Some(t) = template {
            for spec in t.units {
                let product = match spec.goods {
                    TemplateGoods::Goods(p) => Some(p),
                    TemplateGoods::Deposit => Some(
                        country
                            .deposit(site.plot.deposit.ok_or(Key("Нет месторождения"))?)
                            .resource,
                    ),
                    TemplateGoods::QuarryBest => Some(
                        *rules::quarry_products(site.plot)
                            .last()
                            .ok_or(Key("Нет сырья"))?,
                    ),
                    TemplateGoods::Study(_) => None,
                };
                if product.is_some_and(|p| {
                    !rules::product_allowed(country, spec.kind, p, Some(plot), Some(kind))
                }) {
                    return Err(phrase!("Шаблон не подходит участку"));
                }
                let mut unit = Unit::new(spec.kind, product);
                if let TemplateGoods::Study(industry) = spec.goods {
                    unit.line = Line::first_of(Some(industry));
                }
                unit.extra = spec.extra.to_vec();
                unit.sources = if spec.kind == UnitKind::Purchase {
                    self.suppliers(
                        country,
                        site.city_id,
                        product.ok_or(Key("Нужен товар закупки"))?,
                    )
                } else {
                    spec.sources
                        .iter()
                        .map(|slot| {
                            Source::Unit(UnitRef {
                                building: id,
                                slot: slot - 1,
                            })
                        })
                        .collect()
                };
                b.units[usize::from(spec.slot - 1)] = Some(unit);
                cost += spec.kind.def().cost;
            }
        }
        let c = self.owner();
        c.pay(cost)?;
        if let Some(plan) = materials {
            plan.consume(c);
        }
        c.next_building = next;
        c.buildings.push(b);
        Ok(phrase!(
            "{kind} — построено за {cost}",
            kind = kind.def().name,
            cost = crate::format::money(cost)
        ))
    }

    pub(super) fn remove(&mut self, country: &Country, id: BuildingId, sell: bool) -> Reply {
        let b = self.company().building(id).filter(|_| sell);
        let demand = b.and_then(|b| self.world.sale_demand(country, b));
        let c = self.owner();
        if c.credit.collateral(id).is_some() {
            return Err(phrase!("Здание в залоге"));
        }
        let b = c.building(id).ok_or(Key("Здание не найдено"))?;
        if sell && b.kind.def().property.is_none() {
            return Err(phrase!("Продать можно только недвижимость"));
        }
        if let Some(demand) = demand {
            demand.check()?;
        }
        let amount = if sell {
            rules::property_value(b.kind, b.floors, b.occupied, b.rent)
        } else {
            b.kind.invested(b.floors) * DEMOLISH_REFUND
        };
        c.drop_building(country, id);
        if sell {
            c.earn(amount);
        } else {
            c.cash += amount;
        }
        Ok(phrase!(
            "Здание убрано, получено {amount}",
            amount = crate::format::money(amount)
        ))
    }

    fn property(&self, id: BuildingId) -> Result<(&OwnedBuilding, Property), Phrase> {
        let b = self
            .company()
            .building(id)
            .ok_or(Key("Здание не найдено"))?;
        Ok((b, b.kind.def().property.ok_or(Key("Это не недвижимость"))?))
    }

    pub(super) fn add_floor(&mut self, country: &Country, id: BuildingId) -> Reply {
        let (b, kind) = self.property(id)?;
        if b.floors >= kind.def().max_floors {
            return Err(phrase!("Достигнута максимальная высота"));
        }
        let city = country.city_of(b.plot).ok_or(Key("Город не найден"))?;
        let plan = rules::materials_plan(country, self.company(), kind, city, 1);
        let c = self.owner();
        c.pay(kind.def().floor_cost + plan.cost)?;
        plan.consume(c);
        c.building_mut(id).unwrap().floors += 1;
        Ok(phrase!("Этаж построен"))
    }

    pub(super) fn sell_units(&mut self, country: &Country, id: BuildingId, n: u32) -> Reply {
        let (b, kind) = self.property(id)?;
        let free = rules::property_space(kind, b.floors)
            .saturating_sub(b.sold)
            .saturating_sub(b.occupied.floor() as u32);
        if kind != Property::Housing || n == 0 || n > free {
            return Err(phrase!("Нет столько свободных квартир"));
        }
        let site = country.site(b.plot).ok_or(Key("Участок не найден"))?;
        let demand = self.world.sale_demand(country, b);
        let demand = demand.ok_or(Key("Участок не найден"))?;
        demand.check()?;
        if n > demand.homes {
            return Err(phrase!(
                "Столько покупателей нет, сейчас их {homes}",
                homes = demand.homes
            ));
        }
        let c = self.owner();
        c.building_mut(id).unwrap().sold += n;
        c.earn_at(id, f64::from(n) * rules::apartment_price(&site));
        Ok(phrase!("Продано квартир: {n}", n))
    }

    pub(super) fn set_rent(&mut self, country: &Country, id: BuildingId, rent: f64) -> Reply {
        let (b, kind) = self.property(id)?;
        let market =
            rules::market_rent(kind, &country.site(b.plot).ok_or(Key("Участок не найден"))?);
        if !(market * 0.2..=market * 5.0).contains(&rent) {
            return Err(phrase!("Аренда от 20% до 500% рыночной"));
        }
        self.owner().building_mut(id).unwrap().rent = rent.floor();
        Ok(phrase!("Аренда изменена"))
    }

    pub(super) fn set_unit(&mut self, at: UnitRef, kind: UnitKind) -> Reply {
        let c = self.owner();
        let b = c.building(at.building).ok_or(Key("Здание не найдено"))?;
        let i = usize::from(at.slot);
        if i >= UNIT_SLOTS || b.units[i].is_some() || !b.kind.def().units.contains(&kind) {
            return Err(phrase!("Здесь нельзя открыть этот отдел"));
        }
        c.pay(kind.def().cost)?;
        c.building_mut(at.building).unwrap().units[i] = Some(Unit::new(kind, None));
        Ok(phrase!("Отдел открыт"))
    }

    pub(super) fn remove_unit(&mut self, at: UnitRef) -> Reply {
        let c = self.owner();
        c.unit(at).ok_or(Key("Отдел не найден"))?;
        c.building_mut(at.building).unwrap().units[usize::from(at.slot)] = None;
        for u in c
            .buildings
            .iter_mut()
            .flat_map(|b| b.units.iter_mut().flatten())
        {
            u.sources.retain(|s| *s != Source::Unit(at));
        }
        Ok(phrase!("Отдел закрыт"))
    }

    pub(super) fn edit_unit(
        &mut self,
        country: &Country,
        at: UnitRef,
        change: UnitAction,
    ) -> Reply {
        use UnitAction::*;
        let c = self.company();
        let b = c.building(at.building).ok_or(Key("Здание не найдено"))?;
        let city = country.city_of(b.plot).ok_or(Key("Город не найден"))?;
        let mut u = c.unit(at).ok_or(Key("Отдел не найден"))?.clone();
        let kind = u.kind;
        match change {
            Upgrade if u.level < MAX_UNIT_LEVEL => {
                self.owner().pay(kind.upgrade_cost(u.level))?;
                u.level += 1;
            }
            Product(p)
                if !kind.def().bank
                    && rules::product_allowed(country, kind, p, Some(b.plot), Some(b.kind)) =>
            {
                if u.product != Some(p) {
                    u.sources.retain(|s| !matches!(s, Source::Firm(_)));
                    u.generation = None;
                }
                u.product = Some(p);
                u.extra.retain(|&x| x != p && x.category() == p.category());
            }
            Extra(i, value) if i < MULTI_MAX - 1 && i <= u.extra.len() => {
                if i < u.extra.len() {
                    u.extra.remove(i);
                } else if value.is_none() {
                    return Err(phrase!("Товар не найден"));
                }
                if let Some(p) = value {
                    rules::extra_allowed(country, &u, p, Some(b.plot), Some(b.kind))
                        .map_err(|e| e.message(country))?;
                    u.extra.insert(i, p);
                }
            }
            AddSource(src) => {
                rules::source_allowed(country, c, at, src).map_err(|e| e.message(country))?;
                u.sources.push(src);
            }
            ClearSources => u.sources.clear(),
            Carrier(id) => {
                if !matches!(kind, UnitKind::Sales | UnitKind::Purchase) {
                    return Err(phrase!("Перевозчика выбирают оптовый сбыт и закупка"));
                }
                if matches!(id, HaulierId::Hired { owner, .. } if owner == self.player) {
                    return Err(phrase!(
                        "Свою компанию выберите как свой автопарк — он возит бесплатно"
                    ));
                }
                let fleets = self.world.open_fleets(country);
                let actual = rules::haulier_for(country, c, &fleets.hauliers, Some(id), city);
                if actual.id != id {
                    return Err(phrase!("Эта компания не работает в вашем городе"));
                }
                u.carrier = Some(id);
                let name = self.haulier_name(country, id);
                *self.owner().unit_mut(at).unwrap() = u;
                return Ok(phrase!(
                    "Перевозчик: {name} ({kind})",
                    name,
                    kind = actual.kind.def().name
                ));
            }
            OpenFleet(on) => return self.owner().open_fleet(at, on),
            Tariff(part, rate) => return self.owner().set_tariff(at, part, rate),
            Price(p, price)
                if kind == UnitKind::Retail
                    && (0.01..=1e6).contains(&price)
                    && u.products().any(|x| x == p) =>
            {
                u.prices.retain(|(x, _)| *x != p);
                u.prices.push((p, crate::rounding::round2(price)));
            }
            Salary(salary) if kind.workers(u.level) > 0 => {
                let wage = self.world.cities.get(city).wage;
                if salary.is_some_and(|x| !(wage * 0.3..=wage * 5.0).contains(&x)) {
                    return Err(phrase!("Зарплата от 30% до 500% средней"));
                }
                u.salary = salary.map(f64::floor);
            }
            Budget(v) if kind == UnitKind::Advertise && (0.0..=100_000.0).contains(&v) => {
                u.budget = v.floor()
            }
            Research(line)
                if kind == UnitKind::Research
                    && (line.def().kind == LineKind::Bank) == b.kind.def().bank =>
            {
                u.line = Some(line)
            }
            Generation(n)
                if kind == UnitKind::Manufacture
                    && u.product.is_some_and(|p| {
                        generation_line(p).is_some() && n <= c.studied.newest_generation(p)
                    }) =>
            {
                u.generation = Some(n)
            }
            Export(on) if kind == UnitKind::Sales => u.export = on,
            _ => {
                return Err(phrase!(
                    "Недопустимое действие или значение для этого отдела"
                ));
            }
        }
        *self.owner().unit_mut(at).unwrap() = u;
        Ok(phrase!("Отдел обновлён"))
    }
}

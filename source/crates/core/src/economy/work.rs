//! Ручная работа персонажа: смена в отделе, опыт и доставка груза самому.

use super::World;
use super::shift::{Shift, Today, Trade};
use crate::character::{Stat, xp_need};
use crate::company::{Company, CompanyId, Shipment, UnitRef};
use crate::config::{DRIVE_BONUS, MAX_STAT};
use crate::country::Country;
use crate::format::money;
use crate::units::UnitKind;
use di_lang::{Key, Phrase, num, phrase};

/// Опыт силы за доставку груза самому.
const DRIVE_XP: f64 = 30.0;
/// Меньше за доставку не платят, $.
const DRIVE_MIN_PAY: f64 = 300.0;

/// Итог ручной работы.
#[derive(Clone, Debug, PartialEq)]
pub struct Worked {
    /// Сделано единиц; 0 — работать было не с чем.
    pub amount: f64,
    /// Сообщение игроку.
    pub text: Phrase,
}

impl Worked {
    /// `done` с количеством или `empty`, если сделать ничего не удалось.
    fn units(amount: f64, done: Key, empty: Key) -> Self {
        let text = if amount > 0.0 {
            Phrase::new(done.0, [("amount", amount.into())])
        } else {
            empty.into()
        };
        Self { amount, text }
    }
}

impl World {
    /// Смена персонажа в отделе. `accuracy`, `0..=1`, — результат мини-игры.
    /// Энергию и опыт списывает и начисляет команда. `None` — работать здесь нельзя.
    pub fn work(
        &mut self,
        country: &Country,
        id: CompanyId,
        at: UnitRef,
        accuracy: f64,
    ) -> Option<Worked> {
        let hired = self.open_fleets(country);
        let company = self.companies.get_mut(id.index())?;
        let building = company.building(at.building).filter(|b| !b.stored)?;
        let site = country.site(building.plot)?;
        let unit = company.unit(at)?;
        let (kind, product) = (unit.kind, unit.product?);
        let level = f64::from(company.stats.get(kind.def().stat)) - 1.0;
        let skill = 1.0 + 0.1 * level;
        let effort = 0.5 + 0.5 * accuracy;
        let n = (kind.capacity(1, Some(product)) * 0.3 * skill * effort).floor();
        let n = n.max(1.0);

        let mut trade = Trade::default();
        let today = Today {
            country,
            cities: &self.cities,
            firms: &self.firms,
            banks: &[],
            hired: &hired,
        };
        let mut shift = Shift::new(today, id, company, &mut trade);
        let worked = match kind {
            UnitKind::Advertise => {
                let add = 0.5 * (1.0 + 0.05 * level) * effort;
                let brand = &mut shift.company.brand[product.index()];
                *brand = (*brand + add).min(100.0);
                Worked {
                    amount: 1.0,
                    text: phrase!("Бренд +{add}", add = num(add, 1)),
                }
            }
            UnitKind::Crop | UnitKind::Livestock | UnitKind::Quarrying => {
                let yields = crate::rules::crop_yield(product, site.plot);
                let n = (n * yields).floor().max(1.0);
                shift.harvest(at, product, n);
                Worked::units(n, Key("Получено {amount} шт."), Key(""))
            }
            UnitKind::Mining | UnitKind::Logging => {
                let got = shift.extract(&site, at, product, n);
                Worked::units(
                    got,
                    Key("Добыто {amount} шт."),
                    Key("Запас участка исчерпан"),
                )
            }
            UnitKind::Purchase => {
                let got = shift.pull(at, product, n, site.city_id);
                let empty = Key("Нечего разгружать — проверьте поставщиков");
                Worked::units(got, Key("Разгружено {amount} шт."), empty)
            }
            UnitKind::Manufacture => {
                let bonus = shift.company.stats.get(Stat::Dexterity);
                let bonus = 0.5 * (f64::from(bonus) - 1.0);
                let made = shift.manufacture(at, product, n, bonus, site.city_id);
                Worked::units(made, Key("Собрано {amount} шт."), Key("Не хватает сырья"))
            }
            UnitKind::Sales => {
                let sold = shift.wholesale(at, product, n, site.city_id);
                Worked::units(sold, Key("Отгружено {amount} шт."), Key("Склад пуст"))
            }
            UnitKind::Fleet => {
                let cars = shift.company.unit(at)?.stock.amount(product);
                let pay = (cars * 40.0 * skill * effort).floor();
                if cars > 0.0 {
                    shift.company.earn_at(at.building, pay);
                    Worked {
                        amount: cars,
                        text: phrase!("Развезли заказы по городу: +{pay}", pay = money(pay)),
                    }
                } else {
                    let empty =
                        Key("В автопарке нет машин — подключите закупку фургонов или грузовиков");
                    Worked::units(0.0, empty, empty)
                }
            }
            UnitKind::Retail => {
                let unit = shift.company.unit_mut(at)?;
                let sold = unit.stock.take(product, n).amount;
                let money = sold * unit.price(product);
                // быстрая касса: зал обслужит сегодня больше покупателей
                unit.service = unit.service.max(accuracy);
                shift.company.earn_at(at.building, money);
                let goods = shift.company.goods_at(at.building, product);
                goods.sold += sold;
                goods.earned += money;
                Worked::units(
                    sold,
                    Key("Продано покупателям {amount} шт."),
                    Key("Склад пуст"),
                )
            }
            _ => return None,
        };
        let trips = std::mem::take(&mut shift.results.trips);
        for (offer, amount) in trade.taken {
            self.firms.offers[offer].stock -= amount;
        }
        self.book_trips(&trips);
        Some(worked)
    }
}

impl Shipment {
    /// Премия тому, кто довёз груз сам, $.
    pub fn drive_pay(&self) -> f64 {
        (self.cost * DRIVE_BONUS).floor().max(DRIVE_MIN_PAY)
    }
}

impl Company {
    /// Опыт характеристики; интеллект ускоряет обучение. `true` — уровень вырос.
    pub fn add_xp(&mut self, stat: Stat, amount: f64) -> bool {
        let before = self.stats.get(stat);
        let mut level = before;
        let mut xp = self.xp[stat.index()] + amount * self.stats.bonus(Stat::Intellect, 0.05);
        while level < MAX_STAT && xp >= xp_need(level) {
            xp -= xp_need(level);
            level += 1;
        }
        self.stats.set(stat, level);
        self.xp[stat.index()] = if level >= MAX_STAT { 0.0 } else { xp };
        level > before
    }

    /// Опыт за дело игрока. Новый уровень объявляется в конце ответа `text`.
    pub fn learn(&mut self, stat: Stat, amount: f64, text: Phrase) -> Phrase {
        if self.add_xp(stat, amount) {
            let (name, level) = (stat.def().name, self.stats.get(stat));
            return phrase!("{text} · {name}: новый уровень {level}!", text, name, level);
        }
        text
    }

    /// Сесть за руль самому или отказаться: тогда груз поедет обычным рейсом. `false` — груза нет.
    pub fn set_driving(&mut self, shipment: u32, driving: bool) -> bool {
        let found = self.shipments.iter_mut().find(|s| s.id == shipment);
        found.map(|s| s.driving = driving).is_some()
    }

    /// Игрок довёз груз сам: товар на складе, а рейс оплачен с премией. Возвращает плату, $.
    pub fn finish_drive(&mut self, shipment: u32) -> Option<f64> {
        let i = self.shipments.iter().position(|s| s.id == shipment)?;
        let shipment = self.shipments.remove(i);
        if let Some(unit) = self.unit_mut(shipment.to) {
            unit.stock.add(shipment.product, shipment.lot);
        }
        let pay = shipment.drive_pay();
        self.earn_at(shipment.to.building, pay);
        self.add_xp(Stat::Strength, DRIVE_XP);
        Some(pay)
    }
}

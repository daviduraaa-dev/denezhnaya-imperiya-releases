//! Действия персонажа. Координаты на улице задаются относительно центра города.

use super::{Duration, Game, Reply};
use crate::character::*;
use crate::config::*;
use crate::cosmetics::{CosmeticId, CosmeticKind, Decor, Skin};
use crate::random::Random;
use crate::{Building, BuildingId, CityId, Country, Stat, UnitRef};

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub enum Location {
    Street {
        city: CityId,
        x: f64,
        z: f64,
    },
    Inside {
        building: BuildingId,
        station: Option<u8>,
    },
}

impl Default for Location {
    fn default() -> Self {
        Self::Street {
            city: CityId(0),
            x: 0.0,
            z: 0.0,
        }
    }
}

fn ready(last: Option<Duration>, now: Duration, seconds: f64) -> Result<(), String> {
    if last.is_some_and(|t| now.saturating_sub(t).as_secs_f64() < seconds) {
        return Err("Подождите перед повтором".into());
    }
    Ok(())
}

impl Game {
    pub(super) fn travel(&mut self, country: &Country, city: CityId) -> Reply {
        if city.index() >= country.cities.len() {
            return Err("Город не найден".into());
        }
        self.viewing = None;
        // грузовик остался там, где его бросили: груз едет обычным рейсом
        let _ = self.stop_drive();
        self.location = Location::Street {
            city,
            x: 0.0,
            z: 0.0,
        };
        Ok(country.city(city).name.clone())
    }

    pub(super) fn teleport(&mut self, country: &Country, city: CityId, x: f64, z: f64) -> Reply {
        let town = country.cities.get(city.index()).ok_or("Город не найден")?;
        let plot = town.plot_under(x, z).ok_or("Точка вне города")?;
        if country.site(plot).is_none_or(|s| s.plot.water) {
            return Err("Выберите точку на суше".into());
        }
        if self.driven().is_some_and(|s| s.to_city != city) {
            let _ = self.stop_drive();
        }
        self.viewing = None;
        self.location = Location::Street { city, x, z };
        Ok("На месте".into())
    }

    pub(super) fn enter(&mut self, id: BuildingId) -> Reply {
        self.company()
            .building(id)
            .filter(|b| !b.stored)
            .ok_or("Здание недоступно")?;
        if self.driven().is_some() {
            return Err("Сначала доставьте груз или откажитесь от поездки".into());
        }
        self.viewing = None;
        self.location = Location::Inside {
            building: id,
            station: None,
        };
        Ok("В здании".into())
    }

    pub(super) fn station(&mut self, at: UnitRef) -> Reply {
        if !matches!(self.location,Location::Inside{building,..} if building==at.building)
            || self.company().unit(at).is_none()
        {
            return Err("Рабочее место недоступно".into());
        }
        self.location = Location::Inside {
            building: at.building,
            station: Some(at.slot),
        };
        Ok("У рабочего места".into())
    }

    pub(super) fn work(
        &mut self,
        country: &Country,
        at: UnitRef,
        accuracy: f64,
        now: Duration,
    ) -> Reply {
        if !accuracy.is_finite()
            || self.location
                != (Location::Inside {
                    building: at.building,
                    station: Some(at.slot),
                })
        {
            return Err("Подойдите к рабочему месту и завершите смену".into());
        }
        let c = self.company();
        let stat = c.unit(at).ok_or("Отдел не найден")?.kind.def().stat;
        ready(self.cooldowns.work, now, work_cooldown(c.stats.get(stat)))?;
        if c.energy < WORK_ENERGY {
            return Err("Не хватает энергии".into());
        }
        let accuracy = accuracy.clamp(0.0, 1.0);
        let done = self
            .world
            .work(country, self.player, at, accuracy)
            .ok_or("Здесь нельзя работать")?;
        self.cooldowns.work = Some(now);
        let c = self.owner();
        c.energy -= WORK_ENERGY;
        Ok(c.learn(stat, WORK_XP * (0.5 + 0.5 * accuracy), done.text))
    }

    pub(super) fn train(&mut self, stat: Stat, now: Duration) -> Reply {
        ready(self.cooldowns.train, now, TRAIN_COOLDOWN)?;
        let c = self.owner();
        let level = c.stats.get(stat);
        if level >= MAX_STAT {
            return Err("Максимальный уровень".into());
        }
        if c.energy < TRAIN_ENERGY {
            return Err("Не хватает энергии".into());
        }
        c.pay(train_cost(level))?;
        c.energy -= TRAIN_ENERGY;
        let text = format!("{}: +{TRAIN_XP} опыта", stat.def().name);
        let text = c.learn(stat, TRAIN_XP, text);
        self.cooldowns.train = Some(now);
        Ok(text)
    }

    /// Можно ли искать руду там, где стоит персонаж. Перерыв между попытками проверяет сама разведка.
    pub fn can_prospect(&self, country: &Country) -> Result<(), String> {
        self.company().prospecting_open()?;
        let Location::Street { city, x, z } = self.location else {
            return Err("Сначала выйдите из здания".into());
        };
        let site = country
            .city(city)
            .plot_under(x, z)
            .and_then(|id| country.site(id))
            .ok_or("Вне города")?;
        if site.plot.water || site.plot.zone.def().urban {
            return Err("Разведка возможна только на суше вне застройки".into());
        }
        if self.company().energy < PROSPECT_ENERGY {
            return Err("Не хватает энергии".into());
        }
        self.company().afford(PROSPECT_COST)
    }

    pub(super) fn prospect(&mut self, country: &Country, now: Duration) -> Reply {
        self.can_prospect(country)?;
        let Location::Street { city, x, z } = self.location else {
            return Err("Сначала выйдите из здания".into());
        };
        let town = country.city(city);
        ready(self.cooldowns.prospect, now, PROSPECT_COOLDOWN)?;
        self.owner().pay(PROSPECT_COST)?;
        self.cooldowns.prospect = Some(now);
        self.prospect_attempt += 1;
        let mut rng = Random::part(
            self.world.seed,
            &[
                3,
                self.world.cities.day.into(),
                self.player.0.into(),
                self.prospect_attempt,
            ],
        );
        let c = self.owner();
        c.energy -= PROSPECT_ENERGY;
        let level = c.stats.get(Stat::Intellect);
        // сообщение о новом уровне идёт следом за ответом разведки
        let grown = c.learn(Stat::Intellect, PROSPECT_XP, String::new());
        let best = town
            .deposits
            .iter()
            .copied()
            .filter(|&id| !c.knows(country, id))
            .filter_map(|id| {
                let plot = country.deposit_plot(id)?;
                let (px, pz) = town.plot_center(plot);
                Some((id, plot, px - x, z - pz, (px - x).hypot(z - pz)))
            })
            .min_by(|a, b| a.4.total_cmp(&b.4));
        let Some((id, plot, dx, north, distance)) = best else {
            return Ok(format!(
                "В этом городе найдены все скрытые месторождения{grown}"
            ));
        };
        if distance > prospect_radius(level) {
            let compass = [
                "север",
                "северо-восток",
                "восток",
                "юго-восток",
                "юг",
                "юго-запад",
                "запад",
                "северо-запад",
            ];
            let sector = ((dx.atan2(north).to_degrees() + 22.5).rem_euclid(360.0) / 45.0) as usize;
            return Ok(format!(
                "Слабые признаки руды: {}, ~{} м{grown}",
                compass[sector],
                (distance / 100.0).round() * 100.0
            ));
        }
        if rng.number() >= prospect_chance(level) {
            return Ok(format!("Руда рядом, попробуйте ещё раз{grown}"));
        }
        c.discovered.push(id);
        let d = country.deposit(id);
        Ok(format!(
            "Найдено месторождение: {} (богатство ×{:.1}), запас {}, участок №{}{grown}",
            d.resource.def().name,
            d.richness,
            d.reserve,
            plot.0 + 1
        ))
    }

    pub(super) fn drive(&mut self, country: &Country, id: u32, now: Duration) -> Reply {
        if self.driven().is_some() {
            return Err("Вы уже везёте груз — сначала доставьте его или откажитесь".into());
        }
        let c = self.company();
        let ship = c.shipments.iter().find(|s| s.id == id);
        let ship = ship.ok_or("Груз уже доставлен")?;
        c.unit(ship.to).ok_or("Здание-получатель снесено")?;
        let Location::Street { city, .. } = self.location else {
            return Err("Сначала выйдите из здания на улицу".into());
        };
        let to = &country.city(ship.to_city).name;
        if city != ship.to_city {
            return Err(format!("Груз ждут в городе {to} — сначала приезжайте туда"));
        }
        let text = format!(
            "Везёте «{}» ×{} в город {to} — жёлтый луч отмечает получателя",
            ship.product.def().name,
            ship.lot.amount.floor()
        );
        self.owner().set_driving(id, true);
        self.cooldowns.drive = Some(now);
        Ok(text)
    }

    pub(super) fn stop_drive(&mut self) -> Reply {
        let id = self.driven().ok_or("Вы сейчас ничего не везёте")?.id;
        self.owner().set_driving(id, false);
        self.cooldowns.drive = None;
        Ok("Груз поедет обычным рейсом".into())
    }

    /// Груз у получателя. Время вышло или получателя больше нет — поездка отменяется.
    pub(super) fn finish_drive(&mut self, country: &Country, id: u32, now: Duration) -> Reply {
        let Location::Street { city, x, z } = self.location else {
            return Err("Вы не за рулём".into());
        };
        let to = self.driven().filter(|s| s.id == id);
        let to = to.ok_or("Нет такого рейса")?.to;
        let started = self.cooldowns.drive.unwrap_or(now);
        let late = now.saturating_sub(started).as_secs_f64() > DRIVE_LIMIT;
        let c = self.company();
        let receiver = c.building(to.building).filter(|_| c.unit(to).is_some());
        let Some(plot) = receiver.map(|b| b.plot).filter(|_| !late) else {
            self.stop_drive()?;
            return Ok("Поездка отменена — груз поедет обычным рейсом".into());
        };
        if country.city_of(plot) != Some(city) {
            return Err("Получатель в другом городе".into());
        }
        let (px, pz) = country.city(city).plot_center(plot);
        if (px - x).hypot(pz - z) >= DRIVE_ARRIVE {
            return Err("Подъедьте к зданию получателя".into());
        }
        let before = c.stats.get(Stat::Strength);
        let pay = self.owner().finish_drive(id).ok_or("Груз не найден")?;
        self.cooldowns.drive = None;
        let level = self.company().stats.get(Stat::Strength);
        let mut text = format!(
            "Груз доставлен! Премия за доставку: {}",
            crate::format::money(pay)
        );
        if level > before {
            text += &format!(" · Сила повышена до {level}");
        }
        Ok(text)
    }

    /// Облик одного вида зданий или всех, которым он подходит.
    pub(super) fn wear(&mut self, target: Option<Building>, skin: Option<Skin>) -> Reply {
        let mut count = 0;
        for (&b, look) in Building::ALL.iter().zip(&mut self.looks.0) {
            if target.is_none_or(|t| t == b) && skin.is_none_or(|s| s.fits(b)) {
                look.skin = skin;
                count += 1;
            }
        }
        if count == 0 {
            return Err("Вид не подходит зданию".into());
        }
        Ok(dressed(target, skin.map(Skin::name), count))
    }

    pub(super) fn decorate(&mut self, target: Option<Building>, decor: Option<Decor>) -> Reply {
        let mut count = 0;
        for (&b, look) in Building::ALL.iter().zip(&mut self.looks.0) {
            if target.is_none_or(|t| t == b) {
                look.decor = decor;
                count += 1;
            }
        }
        Ok(dressed(target, decor.map(|d| d.def().name), count))
    }

    // Весь каталог открыт бесплатно.
    pub(super) fn equip(&mut self, id: CosmeticId) -> Reply {
        match id.item().kind {
            CosmeticKind::Series(s, b) => self.wear(Some(b), Some(Skin::Series(s))),
            CosmeticKind::Premium(p) => self.wear(Some(p.def().building), Some(Skin::Premium(p))),
            CosmeticKind::Decor(d) => self.decorate(None, Some(d)),
            CosmeticKind::Set(_) => Ok("Набор уже доступен".into()),
        }
    }
}

/// Ответ на смену облика или украшения.
fn dressed(target: Option<Building>, name: Option<&str>, count: usize) -> String {
    match (target, name) {
        (Some(_), Some(name)) => format!("Надето: {name}"),
        (Some(_), None) => "Снято".into(),
        (None, Some(name)) => format!("«{name}» — на {count} видах зданий"),
        (None, None) => "Снято со всех зданий".into(),
    }
}

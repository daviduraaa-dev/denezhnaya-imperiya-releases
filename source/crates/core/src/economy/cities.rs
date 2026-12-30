//! Живые города: население, работа, зарплаты и медицина.
//!
//! Утром [`Cities::begin_day`] считает занятость и среднюю зарплату, отделы нанимают людей
//! ([`Cities::staff`]), вечером [`Cities::end_day`] — медицина, рождаемость, смертность, переезды
//! и события. Население и экономика города сразу меняют спрос магазинов и недвижимости.

use super::news::{News, Scope};
use crate::affairs::Campaign;
use crate::buildings::Property;
use crate::company::{Company, Unit};
use crate::config::{BASE_WAGE, HIRE_RATE, NEW_HIRE_QUAL, QUIT_RATE, WORKFORCE};
use crate::country::{City, CityId, Country, Profile, SEED};
use crate::products::Product;
use crate::random::Random;
use crate::rounding::round1;
use crate::rules::base_wage;
use crate::setup::Events;
use di_lang::{Key, num, phrase, pieces};

const YEAR: f64 = 360.0;
/// В год: поначалу чуть ниже нуля, без развития город тает.
const BIRTH: f64 = 0.0100;
const DEATH: f64 = 0.0105;
/// Переезжает в год на каждые 100% разницы привлекательности со средней по стране.
const MIGRATION: f64 = 0.03;
/// Мера правительства: в среднем раз в 2 года на город.
const GOVERNMENT_CHANCE: f64 = 1.0 / 720.0;
/// Коллапс чёрного рынка: 0.01% в месяц на город.
const COLLAPSE_CHANCE: f64 = 0.0001 / 30.0;
/// Доля разрыва экономики, которая закрывается за день.
const RECOVERY: f64 = 0.006;
/// Переезжают в основном молодые.
const MIGRANT_AGE: f64 = 29.0;
/// Умирают в среднем на столько лет старше среднего возраста города.
const DEATH_GAP: f64 = 57.0;
/// Меньше жителей в городе не бывает.
const MIN_POPULATION: f64 = 1000.0;

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct CityState {
    /// Жители, дробное. Спрос и интерфейс берут целое: [`CityState::people`].
    pub population: f64,
    /// Месяц назад: для новостей о массовой миграции.
    pub month_ago: f64,
    /// Средний возраст, лет.
    pub age: f64,
    /// Рабочие места NPC-фирм и бюджетников.
    pub jobs: f64,
    /// Зарплата NPC-фирм без влияния компаний, $ в месяц.
    pub base_wage: f64,
    /// Средняя зарплата, $ в месяц.
    pub wage: f64,
    /// Доля безработных.
    pub unemployment: f64,
    /// Безработные, которых сегодня ещё можно нанять.
    pub free: f64,
    /// Квалификация работников NPC-фирм и средняя по городу.
    pub npc_qualification: f64,
    pub qualification: f64,
    /// Медицина `0..=100`: бюджет города, клиники и аптеки компаний, вместе.
    pub state_medicine: f64,
    pub private_medicine: f64,
    pub medicine: f64,
    /// Занято коек в клиниках компаний и продано ими лекарств за сегодня.
    pub beds: f64,
    pub drugs: f64,
    /// Сглаженная доля спроса на лекарства, которую закрыли аптеки.
    pub drugs_share: f64,
    /// Доли населения в год.
    pub birth: f64,
    pub death: f64,
    pub migration: f64,
    /// Экономика `0..=1`: коллапс чёрного рынка опускает её, потом она восстанавливается.
    pub economy: f64,
    pub collapsed: bool,
    /// Мера правительства: прибавка к рождаемости в год и сколько дней осталось.
    pub birth_bonus: f64,
    pub bonus_days: u32,
}

impl CityState {
    fn new(id: CityId, city: &City) -> Self {
        // беднее город — больше безработных
        let unemployment = (0.04 + 0.08 * (1.25 - city.wealth)).clamp(0.03, 0.12);
        let medicine = (20.0 + 30.0 * city.wealth).clamp(20.0, 65.0);
        let qualification = (40.0 + 15.0 * city.wealth).clamp(35.0, 65.0);
        Self {
            population: city.population,
            month_ago: city.population,
            age: start_age(id, city),
            jobs: city.population * WORKFORCE * (1.0 - unemployment),
            base_wage: base_wage(city),
            wage: base_wage(city),
            unemployment,
            free: 0.0,
            npc_qualification: qualification,
            qualification,
            state_medicine: medicine,
            private_medicine: 0.0,
            medicine,
            beds: 0.0,
            drugs: 0.0,
            drugs_share: 0.0,
            birth: BIRTH,
            death: DEATH,
            migration: 0.0,
            economy: 1.0,
            collapsed: false,
            birth_bonus: 0.0,
            bonus_days: 0,
        }
    }

    /// Жителей, целое число.
    pub fn people(&self) -> f64 {
        self.population.floor()
    }

    /// Как быстро растёт квалификация: учиться легче среди опытных.
    pub fn learn_rate(&self) -> f64 {
        (self.qualification / 50.0).clamp(0.5, 1.5)
    }

    /// Привлекательность для переезда: зарплата с поправкой на цены, шанс найти работу, медицина.
    fn appeal(&self, city: &City) -> f64 {
        let chance = 1.0 - self.unemployment;
        (self.wage / city.price_index / BASE_WAGE)
            * (chance * chance * chance)
            * (0.7 + 0.6 * self.medicine / 100.0)
    }
}

fn start_age(id: CityId, city: &City) -> f64 {
    let base = match city.profile {
        Profile::Business => 34.0,
        Profile::Port => 36.0,
        Profile::Industrial => 37.0,
        Profile::Mining => 38.0,
        Profile::Timber => 43.0,
        Profile::Agro => 44.0,
        Profile::Resort => 47.0,
    };
    let shift = Random::new(SEED + 9100 + id.seed()).range(-3.0, 3.0);
    round1(base + shift - 2.0 * (city.wealth - 1.0))
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Cities {
    /// Сколько дней прожила страна.
    pub day: u32,
    /// По номерам городов.
    pub list: Vec<CityState>,
    /// Частота событий из настроек партии.
    pub events: Events,
    /// Действующие меры городов и государства. В партию пишутся отдельно, см. [`crate::save`].
    #[serde(skip)]
    pub campaigns: Vec<Campaign>,
}

impl Cities {
    pub fn new(country: &Country) -> Self {
        let cities = country.city_ids().zip(&country.cities);
        Self {
            day: 0,
            list: cities.map(|(id, city)| CityState::new(id, city)).collect(),
            events: Events::default(),
            campaigns: Vec::new(),
        }
    }

    pub fn get(&self, id: CityId) -> &CityState {
        &self.list[id.index()]
    }

    pub fn get_mut(&mut self, id: CityId) -> &mut CityState {
        &mut self.list[id.index()]
    }

    /// Дневной спрос города на товар.
    pub fn demand(&self, country: &Country, id: CityId, product: Product) -> f64 {
        let state = self.get(id);
        let city = country.city(id);
        city.demand(product, state.people(), state.economy) * self.mood(id, product)
    }

    /// Дневной спрос всей страны.
    pub fn country_demand(&self, country: &Country, product: Product) -> f64 {
        let demands = country
            .city_ids()
            .map(|id| self.demand(country, id, product));
        demands.fold(0.0, |sum, n| sum + n)
    }

    /// Утро: сколько людей уже работает в компаниях, средняя зарплата и свободные руки.
    pub fn begin_day(&mut self, country: &Country, companies: &[Company]) {
        #[derive(Clone, Copy, Default)]
        struct Work {
            staff: f64,
            payroll: f64,
            qualification: f64,
        }
        let mut work = vec![Work::default(); self.list.len()];
        let here = companies.iter().filter(|c| !c.away);
        for building in here.flat_map(|c| &c.buildings) {
            let city = country.city_of(building.plot);
            let Some(city) = city.filter(|_| !building.stored) else {
                continue;
            };
            let sum = &mut work[city.index()];
            for (_, unit) in building.units().filter(|(_, u)| u.staff > 0.0) {
                sum.staff += unit.staff;
                sum.payroll += unit.staff * unit.salary.unwrap_or(self.get(city).wage);
                sum.qualification += unit.staff * unit.qualification;
            }
        }
        for (state, work) in self.list.iter_mut().zip(work) {
            let workforce = state.population * WORKFORCE;
            let jobs = state.jobs * state.economy;
            let base = state.base_wage * (0.5 + 0.5 * state.economy);
            let busy = jobs + work.staff;
            state.beds = 0.0;
            state.drugs = 0.0;
            state.free = (workforce - jobs - work.staff).max(0.0);
            state.unemployment = (1.0 - busy / workforce).clamp(0.0, 1.0);
            state.wage = (jobs * base + work.payroll) / busy.max(1.0);
            // работники NPC — «выборкой» в 500 человек, чтобы опытные люди компаний заметно поднимали среднюю
            let sample = jobs.min(500.0);
            state.qualification = (sample * state.npc_qualification + work.qualification)
                / (sample + work.staff).max(1.0);
        }
    }

    /// Найм и увольнения в отделе на сегодня. Ниже 60% средней зарплаты люди уходят,
    /// выше средней — переманиваются и занятые. Новички приходят с низкой квалификацией.
    pub fn staff(&mut self, city: CityId, unit: &mut Unit) {
        let state = self.get_mut(city);
        let need = f64::from(unit.kind.workers(unit.level));
        let ratio = unit.salary.unwrap_or(state.wage) / state.wage;
        if ratio < 0.6 {
            let quit = (unit.staff * QUIT_RATE).floor().max(1.0).min(unit.staff);
            unit.staff -= quit;
            state.free += quit;
        } else if unit.staff > need {
            state.free += unit.staff - need;
            unit.staff = need;
        } else if unit.staff < need {
            let lured = if ratio > 1.0 {
                state.jobs * 0.0005 * (ratio - 1.0)
            } else {
                0.0
            };
            let speed = ((ratio - 0.6) / 0.4).clamp(0.0, 1.0);
            let hire = (need - unit.staff)
                .min((need * HIRE_RATE * speed).ceil().max(1.0))
                .min((state.free + lured).floor());
            if hire > 0.0 {
                unit.qualification =
                    (unit.qualification * unit.staff + NEW_HIRE_QUAL * hire) / (unit.staff + hire);
                unit.staff += hire;
                state.free = (state.free - hire).max(0.0);
            }
        }
    }

    /// Временная мера правительства: рождаемость выше или ниже на полгода–год.
    pub fn government(
        &mut self,
        country: &Country,
        city: CityId,
        good: bool,
        rng: &mut Random,
        news: &mut News,
    ) {
        let day = self.day;
        let state = self.get_mut(city);
        state.birth_bonus = if good { 0.004 } else { -0.004 };
        state.bonus_days = rng.integer(180, 360) as u32;
        let name = &country.city(city).name;
        let mut text = if good {
            phrase!(
                "«{name}»: правительство ввело выплаты семьям — рождаемость вырастет на ближайший год.",
                name
            )
        } else {
            phrase!(
                "«{name}»: правительство урезало бюджет роддомов — рождаемость снизится на ближайший год.",
                name
            )
        };
        if state.private_medicine >= 50.0 {
            text = text.then(Key(
                " Частная медицина города почти не даёт этому повлиять.",
            ));
        }
        news.add(Scope::Region, day, Some(city), text);
    }

    /// Коллапс чёрного рынка: рабочих мест и спроса меньше, зарплаты ниже, часть жителей уезжает.
    /// Потом экономика за несколько месяцев возвращается.
    pub fn collapse(&mut self, country: &Country, city: CityId, rng: &mut Random, news: &mut News) {
        let state = self.get_mut(city);
        state.economy = state.economy.min(rng.range(0.55, 0.75));
        state.collapsed = true;
        let flee = state.population * rng.range(0.03, 0.08);
        self.resettle(city, flee);
        let (name, people) = (&country.city(city).name, pieces(flee));
        let text = phrase!(
            "Коллапс в «{name}»: теневой рынок обрушил экономику — \
             спрос и зарплаты упали, уехали {people} жителей.",
            name,
            people
        );
        news.add(Scope::World, self.day, Some(city), text);
    }

    /// Жители уезжают в другие города, пропорционально их населению.
    fn resettle(&mut self, from: CityId, people: f64) {
        let state = self.get_mut(from);
        let people = people.min(state.population - MIN_POPULATION);
        if people <= 0.0 {
            return;
        }
        state.population -= people;
        let others = |(i, _): &(usize, &mut CityState)| *i != from.index();
        let all = self.list.iter_mut().enumerate().filter(others);
        let total = all.fold(0.0, |sum, (_, s)| sum + s.population);
        for (_, state) in self.list.iter_mut().enumerate().filter(others) {
            state.population += people * state.population / total;
        }
    }

    /// Вечер: медицина, рождаемость, смертность, переезды, события.
    pub fn end_day(&mut self, country: &Country, rng: &mut Random, news: &mut News) {
        self.day += 1;
        self.treat(country);
        self.live(country, news);
        self.happen(country, rng, news);
        if self.day.is_multiple_of(30) {
            self.close_month(country, news);
        }
    }

    /// Медицина дня: клиники и аптеки компаний дополняют государственную.
    fn treat(&mut self, country: &Country) {
        let clinic_pool = Property::Clinic.def().pool;
        for id in country.city_ids() {
            let demand = self.demand(country, id, Product::Drugs);
            let state = self.get_mut(id);
            let covered = if demand > 0.0 {
                (state.drugs / demand).min(1.0)
            } else {
                0.0
            };
            state.drugs_share += (covered - state.drugs_share) * 0.05;
            let patients = (state.population * clinic_pool).max(1.0);
            let clinics = (state.beds / patients).min(1.0);
            state.private_medicine = 100.0 * (0.6 * clinics + 0.4 * state.drugs_share);
            let public = state.state_medicine * (1.0 - 0.5 * state.private_medicine / 100.0);
            state.medicine = (public + state.private_medicine).clamp(0.0, 100.0);
        }
    }

    /// Сколько людей приехало в каждый город за день (меньше нуля — уехало).
    fn moves(&self, country: &Country) -> Vec<f64> {
        let cities = || self.list.iter().zip(&country.cities);
        let appeal: Vec<_> = cities().map(|(state, city)| state.appeal(city)).collect();
        let (mut sum, mut people) = (0.0, 0.0);
        for (state, appeal) in self.list.iter().zip(&appeal) {
            sum += appeal * state.population;
            people += state.population;
        }
        let mean = sum / people;

        let (mut total_out, mut total_weight) = (0.0, 0.0);
        // меньше нуля — уезжают, иначе — доля города среди тех, кто принимает
        let flows = cities().zip(&appeal).map(|((state, city), appeal)| {
            let rate = (MIGRATION * (appeal / mean - 1.0)).clamp(-0.06, 0.06);
            if rate < 0.0 {
                // бедные и маленькие города теряют людей быстрее
                let small = (1.0 - state.population / 150_000.0).max(0.0);
                let poor = (1.0 - city.wealth).max(0.0);
                let out = state.population * -rate * (1.0 + small + 2.0 * poor) / YEAR;
                total_out += out;
                -out
            } else {
                let weight = state.population * rate;
                total_weight += weight;
                weight
            }
        });
        let mut flows: Vec<_> = flows.collect();
        for flow in flows.iter_mut().filter(|flow| **flow > 0.0) {
            *flow = total_out * *flow / total_weight;
        }
        flows
    }

    fn live(&mut self, country: &Country, news: &mut News) {
        let moves = self.moves(country);
        for ((id, state), moved) in country.city_ids().zip(&mut self.list).zip(moves) {
            let care = state.medicine - 50.0;
            // частная медицина гасит и пользу, и вред временных мер правительства
            state.birth = BIRTH + 0.004 * care / 50.0 - 0.03 * (state.unemployment - 0.07).max(0.0)
                + state.birth_bonus * (1.0 - state.private_medicine / 100.0);
            state.death = DEATH - 0.003 * care / 50.0;
            state.migration = moved * YEAR / state.population;

            // все стареют на день, рождённым 0 лет, умершие старше среднего, переезжают молодые
            let people = state.population;
            let died = people * state.death / YEAR;
            let years = state.age * people + people / YEAR - died * (state.age + DEATH_GAP)
                + moved * MIGRANT_AGE;
            let natural = people * (state.birth - state.death) / YEAR;
            state.population = (people + natural + moved).max(MIN_POPULATION);
            state.age = (years / state.population).clamp(18.0, 70.0);

            if state.economy < 1.0 {
                state.economy = (state.economy + (1.0 - state.economy) * RECOVERY).min(1.0);
                if state.economy > 0.995 {
                    state.economy = 1.0;
                }
                if state.collapsed && state.economy > 0.97 {
                    state.collapsed = false;
                    let name = &country.city(id).name;
                    let text = phrase!(
                        "«{name}» оправился после коллапса: рабочие места и спрос вернулись.",
                        name
                    );
                    news.add(Scope::Region, self.day, Some(id), text);
                }
            }
            state.bonus_days = state.bonus_days.saturating_sub(1);
            if state.bonus_days == 0 {
                state.birth_bonus = 0.0;
            }
        }
    }

    fn happen(&mut self, country: &Country, rng: &mut Random, news: &mut News) {
        // Числа берутся из генератора в том же порядке при любой частоте; при обычной
        // вероятности те же, что в исходной игре: мера раз в 2 года, хорошая или плохая поровну.
        let (good, bad) = (self.events.good.factor(), self.events.bad.factor());
        for id in country.city_ids() {
            if self.get(id).bonus_days == 0 && rng.number() < GOVERNMENT_CHANCE * (good + bad) / 2.0
            {
                let good = rng.number() < good / (good + bad);
                self.government(country, id, good, rng, news);
            }
            if rng.number() < COLLAPSE_CHANCE * bad {
                self.collapse(country, id, rng, news);
            }
        }
    }

    /// Раз в месяц: массовая миграция, от 5% — мировая новость, от 2% — региональная.
    fn close_month(&mut self, country: &Country, news: &mut News) {
        for (id, state) in country.city_ids().zip(&mut self.list) {
            let change = state.population / state.month_ago - 1.0;
            state.month_ago = state.population;
            let scope = match change.abs() {
                big if big >= 0.05 => Scope::World,
                small if small >= 0.02 => Scope::Region,
                _ => continue,
            };
            let (name, percent) = (&country.city(id).name, change.abs() * 100.0);
            let text = if change < 0.0 {
                phrase!(
                    "Массовый отъезд: за месяц «{name}» потерял {percent}% жителей.",
                    name,
                    percent = num(percent, 1)
                )
            } else {
                phrase!(
                    "Новосёлы: за месяц население «{name}» выросло на {percent}%.",
                    name,
                    percent = num(percent, 1)
                )
            };
            news.add(scope, self.day, Some(id), text);
        }
    }
}

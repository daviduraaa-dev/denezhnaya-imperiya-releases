//! Панель выбранной клетки (`renderPanel`): что на клетке, что здесь можно построить, выбор вида
//! с макетом, снос, этажи, вход в здание.
//!
//! Содержимое собирает [`contents`] — обычная функция без Bevy, её проверяют тесты. Вид — по
//! макету интерфейса GPT (ветка `work/map-and-design`): панель справа под верхней строкой,
//! вкладки «Шаблоны / Здания / Земля», рядом столбец отраслей со счётчиками, список по страницам.

use bevy::{picking::events::PointerClick, prelude::*};
use di_core::{
    Building, BuildingId, CityId, Command, Company, Country, Game, PlotId, Product, Unit, UnitKind,
    UnitRef, Zone,
    command::UnitAction,
    config::{DEMOLISH_REFUND, FOREST_REGROW, FREIGHT_FEE, FREIGHT_KG, FREIGHT_KM, STOCK_DAYS},
    cosmetics::{Decor, Look, Skin},
    country::{Fare, Haulier, HaulierId},
    finance::TariffPart,
    rules,
    templates::{TEMPLATES, Template},
    transport::Carrier,
};
use di_lang::{Key, Lang, Phrase, num, price, tr};

use super::{Layer, MapView, sector::Sector};
use crate::city::{
    CityAssets, GameCountry,
    catalog::Catalog,
    simulation::{ActionReply, Current, Session},
};
pub use crate::lines::Tone;
use crate::lines::money;
use crate::lines::{self, Act as Press, Field, Live, Scrolls, Shown, Typed};
use crate::sound::Cue;
use crate::stickers::Sticker;
use crate::widgets::{
    CELL, EDGE, GOLD, INK, LIGHT, OFF, UiFont, button, card, card_node, said, text,
};

pub struct PanelPlugin;

impl Plugin for PanelPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_ui).add_systems(
            Update,
            (keys, buttons, tariffs, replies, refresh, show_bars)
                .chain()
                .after(super::MapSystems)
                .run_if(not(resource_exists::<di_game::lobby::Lobby>)),
        );
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    /// Готовые предприятия с отделами.
    #[default]
    Templates,
    /// Пустые здания.
    Build,
    Land,
}

/// Сколько вариантов на странице списка.
pub const PAGE: usize = 6;

/// Что строится и какой вид смотрим.
#[derive(Clone, Debug, PartialEq)]
pub struct Picker {
    pub act: Act,
    pub kind: Building,
    /// Номер вида в списке здания.
    pub index: u8,
    /// Надпись кнопки подтверждения.
    pub label: String,
    pub floors: u32,
}

/// Примерка облика и украшения на своём здании: пока не надето, их видно только на его клетке.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fitting {
    pub building: BuildingId,
    pub kind: Building,
    pub look: Look,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Build,
    Template(&'static str),
    SetStyle(BuildingId),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Tab(Tab),
    Pick(Picker),
    /// Примерить на здании.
    Fit(Fitting),
    /// Надеть примеренное на здания этого вида или на все, которым оно подходит.
    Wear {
        everywhere: bool,
    },
    /// Листать виды: −1 назад, +1 дальше.
    Turn(i8),
    Confirm,
    Cancel,
    Enter(BuildingId),
    /// Открыть здание в окне «Бизнес».
    Manage(BuildingId),
    AddFloor(BuildingId),
    /// Первое нажатие спрашивает, второе сносит.
    Demolish(BuildingId),
    /// Принимать ли заказы других компаний в автопарк.
    OpenFleet(UnitRef, bool),
    /// Показать или спрятать список перевозчиков отдела.
    Carriers(UnitRef),
    Carrier(UnitRef, HaulierId),
    /// Повезти груз с этим номером самому.
    Drive(u32),
    StopDrive,
    Layer(Layer),
    Filter(Sector),
    Page(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Title(String),
    Heading(String),
    /// Пояснение приглушённым цветом.
    Note(String),
    /// Сведения обычным цветом.
    Text(String),
    Button(String, Action, Tone),
    /// Кнопки в одну строку.
    Row(Vec<(String, Action, Tone)>),
    /// Поле ввода: подпись, что вводится, значение.
    Field(String, Field, String),
    /// Столбец отраслей рядом с панелью: отрасль и сколько вариантов в ней.
    Filters(Vec<(Sector, usize)>),
}

/// Состояние панели между кадрами.
#[derive(Resource, Default)]
pub struct Panel {
    pub tab: Tab,
    pub sector: Sector,
    pub page: usize,
    pub picker: Option<Picker>,
    pub fitting: Option<Fitting>,
    pub confirm: Option<BuildingId>,
    /// Отдел, которому выбирают перевозчика.
    pub carriers: Option<UnitRef>,
    /// Последний ответ экономики на команду с карты.
    pub status: Option<di_core::finance::Reply>,
    /// Клетка и здание на ней: при смене — прокрутка и вопрос о сносе сбрасываются.
    shown: Option<(PlotId, Option<BuildingId>)>,
    /// Ждём ответа на свою команду.
    waiting: bool,
}

/// Что видно на клетке.
pub struct Context<'a> {
    pub country: &'a Country,
    pub game: &'a Game,
    pub catalog: &'a Catalog,
    pub plot: PlotId,
}

/// Здание компании на клетке.
fn standing(company: &Company, plot: PlotId) -> Option<&di_core::company::OwnedBuilding> {
    company
        .buildings
        .iter()
        .find(|b| b.plot == plot && !b.stored)
}

/// Названия видов здания по порядку номеров.
pub fn styles(catalog: &Catalog, kind: Building) -> Vec<String> {
    let list = catalog.for_building(kind.key());
    list.iter()
        .map(|id| {
            let name = &catalog.model(catalog.find(id)).name;
            if name.is_empty() {
                id.clone()
            } else {
                style_name(name)
            }
        })
        .collect()
}

/// Название вида из каталога моделей: части через точку переводятся по одной.
fn style_name(name: &str) -> String {
    // без перевода: «вариант» и «вид» здесь — слова из каталога
    let part = |part: &str| match part.split_once(' ') {
        Some(("вариант", number)) => tr!("вариант {number}", number),
        Some(("вид", number)) => tr!("вид {number}", number),
        _ => di_lang::translated(part),
    };
    let parts: Vec<_> = name.split(" · ").map(part).collect();
    parts.join(" · ")
}

pub fn template_cost(t: &Template, price: f64) -> f64 {
    t.building.def().cost + price + t.units.iter().map(|u| u.kind.def().cost).sum::<f64>()
}

pub fn contents(cx: &Context, panel: &Panel) -> Vec<Line> {
    let Context {
        country,
        game,
        catalog,
        plot,
    } = *cx;
    let Some(site) = country.site(plot) else {
        return Vec::new();
    };
    let (city, p) = (site.city, site.plot);
    let mut out = Vec::new();
    let title = |out: &mut Vec<Line>, t: String| out.push(Line::Title(t));
    let note = |out: &mut Vec<Line>, t: String| out.push(Line::Note(t));
    let text = |out: &mut Vec<Line>, t: String| out.push(Line::Text(t));

    let district = city
        .districts
        .get(usize::from(p.district))
        .map_or(Key(""), |d| d.name);
    let zone = p.zone.def().name;
    let mut place = district.to_string();
    if district != zone {
        place += &format!(" ({})", zone.to_lowercase());
    }
    let place = tr!(
        "{place} · {city} · клетка #{plot}",
        place,
        city = &city.name,
        plot = plot.0 + 1
    );

    if p.water {
        title(&mut out, tr!("Вода"));
        note(&mut out, place);
        note(
            &mut out,
            tr!("На воде строить нельзя. Клетки берега влажнее — там позже появится рыболовство."),
        );
        return out;
    }

    if let Some(pk) = &panel.picker {
        let names = styles(catalog, pk.kind);
        title(&mut out, tr!("Вид здания"));
        note(&mut out, place);
        let name = names.get(usize::from(pk.index)).map_or("", String::as_str);
        text(
            &mut out,
            tr!(
                "{name}  ·  {number} из {count}",
                name,
                number = pk.index + 1,
                count = names.len()
            ),
        );
        note(
            &mut out,
            tr!("Макет показан на клетке. Листайте виды и подтвердите."),
        );
        out.push(Line::Row(vec![
            (tr!("← Назад"), Action::Turn(-1), Tone::Plain),
            (tr!("Дальше →"), Action::Turn(1), Tone::Plain),
        ]));
        out.push(Line::Button(pk.label.clone(), Action::Confirm, Tone::Go));
        out.push(Line::Button(tr!("Отмена"), Action::Cancel, Tone::Plain));
        return out;
    }

    let climate = |out: &mut Vec<Line>| {
        let shore = if p.shore {
            tr!(" · берег")
        } else {
            String::new()
        };
        text(
            out,
            tr!(
                "Почва {fertility} · {temp}°C · влажность {humidity}%{shore}",
                fertility = p.fertility,
                temp = p.temp,
                humidity = p.humidity,
                shore
            ),
        );
        let crops: Vec<_> = [Product::Wheat, Product::Cotton, Product::Milk]
            .iter()
            .map(|&c| {
                let name = c.def().name.to_lowercase();
                format!("{name} ×{}", num(rules::crop_yield(c, p), 2))
            })
            .collect();
        note(out, tr!("Урожай фермы: {crops}", crops = crops.join(", ")));
    };
    let company = game.company();
    // скрытое месторождение не видно, пока его не нашла разведка
    let deposit = p.deposit.filter(|&d| company.knows(country, d));

    if let Some(firm_id) = p.firm {
        let firm = country.firm(firm_id);
        title(&mut out, firm.name.to_string());
        note(&mut out, tr!("{place} · NPC-фирма", place));
        let firms = &game.world.firms;
        for (offer, live) in firm.offers.iter().zip(firms.offers_of(firm_id)) {
            text(
                &mut out,
                tr!(
                    "Опт: {product} — {price}, кач. {quality}, склад {stock}",
                    product = offer.product.def().name,
                    price = price(live.price.now, 2),
                    quality = offer.quality as i64,
                    stock = live.stock.floor() as i64
                ),
            );
        }
        for (shelf, live) in firm.retail.iter().zip(firms.shelves_of(firm_id)) {
            text(
                &mut out,
                tr!(
                    "Розница: {product} — {price}, кач. {quality}, бренд {brand}",
                    product = shelf.product.def().name,
                    price = price(live.price.now, 2),
                    quality = shelf.quality as i64,
                    brand = shelf.brand as i64
                ),
            );
        }
        note(
            &mut out,
            if firm.offers.is_empty() {
                tr!("Конкурент в рознице: делит спрос города с вашими магазинами.")
            } else {
                tr!(
                    "Можно подключить поставщиком в отделе закупки (из другого города — дороже перевозка)."
                )
            },
        );
        return out;
    }

    if let Some(b) = standing(company, plot) {
        let def = b.kind.def();
        if let Some(fitting) = panel.fitting.filter(|f| f.building == b.id) {
            title(&mut out, tr!("Оформление"));
            note(&mut out, place);
            wardrobe(&mut out, fitting, game.looks.0[b.kind.index()]);
            return out;
        }
        title(&mut out, def.name.to_string());
        note(&mut out, place);
        if let Some(property) = def.property {
            let rentable = rules::property_space(property, b.floors).saturating_sub(b.sold);
            text(
                &mut out,
                tr!(
                    "Этажей {floors} · сдано {occupied} из {rentable} · доход {income}/мес",
                    floors = b.floors,
                    occupied = b.occupied.floor() as i64,
                    rentable,
                    income = money(b.estate.income * 30.0)
                ),
            );
        } else {
            let units = b.units.iter().flatten().count();
            note(
                &mut out,
                tr!(
                    "Отделов: {units} / 9 · содержание {upkeep}/день",
                    units,
                    upkeep = money(def.upkeep)
                ),
            );
        }
        if matches!(
            b.kind,
            Building::Mine | Building::OilWell | Building::Forestry
        ) {
            let left = b.reserve.floor() as i64;
            note(
                &mut out,
                if b.reserve_max > 0.0 {
                    let max = b.reserve_max as i64;
                    tr!("Запас: {reserve} / {max}", reserve = left, max)
                } else {
                    tr!("Запас: {reserve}", reserve = left)
                },
            );
        }
        if b.kind == Building::Farm {
            climate(&mut out);
        }
        for (at, unit) in b.units().filter(|(_, u)| u.kind == UnitKind::Fleet) {
            fleet(&mut out, company, at, unit);
        }
        out.push(Line::Button(
            if def.property.is_some() {
                tr!("Управлять: аренда и продажа")
            } else {
                tr!("Управлять: отделы и товары")
            },
            Action::Manage(b.id),
            Tone::Go,
        ));
        out.push(Line::Button(
            tr!("Войти внутрь"),
            Action::Enter(b.id),
            Tone::Plain,
        ));
        out.push(Line::Button(
            tr!("Сменить вид здания"),
            Action::Pick(Picker {
                act: Act::SetStyle(b.id),
                kind: b.kind,
                index: b.style,
                label: tr!("Применить этот вид (бесплатно)"),
                floors: b.floors,
            }),
            Tone::Plain,
        ));
        out.push(Line::Button(
            tr!("Оформление: облик и украшение"),
            Action::Fit(Fitting {
                building: b.id,
                kind: b.kind,
                look: game.looks.0[b.kind.index()],
            }),
            Tone::Plain,
        ));
        if let Some(property) = def.property
            && b.floors < property.def().max_floors
        {
            let plan = rules::materials_plan(country, company, property, site.city_id, 1);
            let cost = property.def().floor_cost + plan.cost;
            out.push(Line::Button(
                tr!(
                    "Достроить этаж — {cost}\n{note}",
                    cost = money(cost),
                    note = plan.note()
                ),
                Action::AddFloor(b.id),
                Tone::Plain,
            ));
        }
        for (at, unit) in b.units() {
            if matches!(unit.kind, UnitKind::Purchase | UnitKind::Sales) {
                let open = panel.carriers == Some(at);
                delivery(&mut out, (country, game), open, at, unit, site.city_id);
            }
        }
        let sure = panel.confirm == Some(b.id);
        let refund = money(b.kind.invested(b.floors) * DEMOLISH_REFUND);
        let label = if sure {
            tr!("Точно снести? Нажмите ещё раз")
        } else {
            tr!("Снести (вернём {refund})", refund)
        };
        out.push(Line::Button(label, Action::Demolish(b.id), Tone::Danger));
        return out;
    }

    let land_info = |out: &mut Vec<Line>| {
        climate(out);
        if let Some(id) = deposit {
            let d = country.deposit(id);
            text(
                out,
                tr!(
                    "Недра: {resource} · богатство ×{richness} · запас {reserve}",
                    resource = d.resource.def().name,
                    richness = num(d.richness, 1),
                    reserve = game.reserve_left(country, id).floor() as i64
                ),
            );
        } else if p.zone == Zone::Forest {
            text(
                out,
                tr!(
                    "Лес: можно поставить лесхоз (древесина восстанавливается {amount} ед./день)",
                    amount = FOREST_REGROW as i64
                ),
            );
        }
        if !p.zone.def().urban {
            let names: Vec<_> = rules::quarry_products(p)
                .iter()
                .map(|q| q.def().name.to_lowercase())
                .collect();
            text(
                out,
                tr!("Карьер здесь даст: {products}", products = names.join(", ")),
            );
        }
    };

    let owner = game
        .world
        .companies
        .iter()
        .enumerate()
        .filter(|&(i, _)| i != game.player.index())
        .find(|(_, c)| standing(c, plot).is_some());
    if let Some((_, other)) = owner {
        title(
            &mut out,
            tr!("Клетка компании {company}", company = &other.name),
        );
        note(&mut out, place);
        land_info(&mut out);
        return out;
    }

    let name = p.decor.map_or(tr!("Свободная клетка"), |d| {
        d.def().name.to_string()
    });
    title(&mut out, name);
    note(&mut out, place);
    let tab = |t: Tab, name: String| {
        let tone = if panel.tab == t {
            Tone::Chosen
        } else {
            Tone::Plain
        };
        (name.to_owned(), Action::Tab(t), tone)
    };
    out.push(Line::Row(vec![
        tab(Tab::Templates, tr!("Шаблоны")),
        tab(Tab::Build, tr!("Здания")),
        tab(Tab::Land, tr!("Земля")),
    ]));
    if panel.tab == Tab::Land {
        land_info(&mut out);
        return out;
    }
    if let Some(d) = deposit {
        let name = country.deposit(d).resource.def().name.to_lowercase();
        text(&mut out, tr!("Здесь месторождение: {name}", name));
    }
    if p.decor.is_some() && p.price > p.land {
        text(
            &mut out,
            tr!(
                "Цена: {price} = земля {land} + выкуп и снос застройки {extra}",
                price = money(p.price),
                land = money(p.land),
                extra = money(p.price - p.land)
            ),
        );
    } else {
        text(&mut out, tr!("Земля: {price}", price = money(p.price)));
    }
    // доступность зависит от здания, а не от набора отделов шаблона
    let allowed: Vec<bool> = Building::ALL
        .iter()
        .map(|&k| rules::can_build(country, company, plot, k).is_ok())
        .collect();
    let can = |kind: Building| allowed[kind.index()];
    let mut choices: Vec<(Building, Option<&'static Template>)> = if panel.tab == Tab::Templates {
        let mut list: Vec<_> = TEMPLATES.iter().map(|t| (t.building, Some(t))).collect();
        // магазины — первыми: с них начинают
        list.sort_by_key(|(kind, _)| *kind != Building::Store);
        list
    } else {
        Building::ALL.iter().map(|&k| (k, None)).collect()
    };
    choices.retain(|&(kind, _)| can(kind));
    out.push(Line::Filters(
        Sector::LIST
            .iter()
            .map(|&(sector, _)| {
                let n = choices
                    .iter()
                    .filter(|(k, t)| sector.matches(*k, *t))
                    .count();
                (sector, n)
            })
            .collect(),
    ));
    choices.retain(|(k, t)| panel.sector.matches(*k, *t));
    if choices.is_empty() {
        note(
            &mut out,
            match panel.sector {
                Sector::Resources => tr!("Выберите лес, месторождение или клетку за городом."),
                Sector::Finance if !can(Building::Bank) => {
                    tr!("Банк доступен со стадии «ООО» на вкладке «Здания».")
                }
                _ => {
                    tr!(
                        "В этой отрасли нет готовых предприятий. Выберите здание и настройте его сами."
                    )
                }
            },
        );
        if panel.tab == Tab::Templates
            && Building::ALL
                .iter()
                .any(|&k| can(k) && panel.sector.matches(k, None))
        {
            out.push(Line::Button(
                tr!("Показать здания"),
                Action::Tab(Tab::Build),
                Tone::Template,
            ));
        }
        out.push(Line::Button(
            tr!("Все отрасли"),
            Action::Filter(Sector::All),
            Tone::Plain,
        ));
        return out;
    }
    let pages = choices.len().div_ceil(PAGE);
    let page = panel.page.min(pages - 1);
    let kind_label = if panel.tab == Tab::Templates {
        tr!("С отделами и связями")
    } else {
        tr!("Пустые здания")
    };
    note(
        &mut out,
        tr!(
            "{list}  ·  цена с землёй  ·  найдено {count}",
            list = kind_label,
            count = choices.len()
        ),
    );
    for &(kind, template) in choices.iter().skip(page * PAGE).take(PAGE) {
        if let Some(t) = template {
            let label = format!("{} — {}", t.name, money(template_cost(t, p.price)));
            let pick = Picker {
                act: Act::Template(t.key),
                kind,
                index: 0,
                label: tr!("Построить: {building}", building = &label),
                floors: 1,
            };
            out.push(Line::Button(
                format!("{label}\n{}", t.desc),
                Action::Pick(pick),
                Tone::Template,
            ));
            continue;
        }
        let def = kind.def();
        let label = match def.property {
            Some(property) => {
                let plan = rules::materials_plan(country, company, property, site.city_id, 1);
                tr!(
                    "{building} — {price} (аренда ~{rent}/мес)\n{note}",
                    building = def.name,
                    price = money(def.cost + plan.cost + p.price),
                    rent = money(rules::market_rent(property, &site)),
                    note = plan.note()
                )
            }
            None => tr!(
                "Пустое здание: {building} — {price}",
                building = def.name,
                price = money(def.cost + p.price)
            ),
        };
        let pick = Picker {
            act: Act::Build,
            kind,
            index: 0,
            label: tr!("Построить: {building}", building = &label),
            floors: 1,
        };
        out.push(Line::Button(label, Action::Pick(pick), Tone::Plain));
    }
    if pages > 1 {
        out.push(Line::Row(vec![
            (
                tr!("‹  Назад"),
                Action::Page((page + pages - 1) % pages),
                Tone::Plain,
            ),
            (
                tr!("{page} / {pages}  ·  Дальше  ›", page = page + 1, pages),
                Action::Page((page + 1) % pages),
                Tone::Plain,
            ),
        ]));
    }
    out
}

/// Облики и украшения списком: нажатие примеряет, отдельная кнопка надевает.
fn wardrobe(out: &mut Vec<Line>, fitting: Fitting, worn: Look) {
    const PLAIN: Key = Key("Обычный облик");
    const BARE: Key = Key("Без украшения");
    let (kind, look) = (fitting.kind.def().name, fitting.look);
    let names = |look: Look| {
        let skin = look.skin.map_or(PLAIN, Skin::name);
        format!("{skin} · {}", look.decor.map_or(BARE, |d| d.def().name))
    };
    out.push(Line::Text(tr!("Надето: {look}", look = names(worn))));
    if look == worn {
        out.push(Line::Note(tr!(
            "Нажмите на облик или украшение — оно сразу появится на здании."
        )));
    } else {
        out.push(Line::Text(tr!("Примеряете: {look}", look = names(look))));
        out.push(Line::Button(
            tr!("Надеть на все здания «{kind}»", kind),
            Action::Wear { everywhere: false },
            Tone::Go,
        ));
    }
    out.push(Line::Button(
        tr!("Сделать так на всех видах зданий"),
        Action::Wear { everywhere: true },
        Tone::Plain,
    ));
    out.push(Line::Button(tr!("Назад"), Action::Cancel, Tone::Plain));

    let mut option = |name: String, desc: Option<String>, on: bool, look: Look| {
        let label = if on {
            format!("• {name}")
        } else {
            name.to_owned()
        };
        let fit = Action::Fit(Fitting { look, ..fitting });
        out.push(Line::Button(label, fit, Tone::chosen(on)));
        if let Some(desc) = desc.filter(|_| on) {
            out.push(Line::Note(desc));
        }
    };
    let mut skins = Skin::all_for(fitting.kind).peekable();
    if skins.peek().is_some() {
        option(
            PLAIN.to_string(),
            None,
            look.skin.is_none(),
            Look { skin: None, ..look },
        );
        for skin in skins {
            let next = Look {
                skin: Some(skin),
                ..look
            };
            option(
                skin.name().to_string(),
                Some(skin.desc().to_string()),
                look.skin == next.skin,
                next,
            );
        }
    }
    option(
        BARE.to_string(),
        None,
        look.decor.is_none(),
        Look {
            decor: None,
            ..look
        },
    );
    for &decor in Decor::ALL {
        let def = decor.def();
        let next = Look {
            decor: Some(decor),
            ..look
        };
        option(
            def.name.to_string(),
            Some(def.desc.to_string()),
            look.decor == next.decor,
            next,
        );
    }
}

/// Сколько грузов отдела перечислять; об остальных — одной строкой.
const SHIPMENTS: usize = 6;

/// Логистика закупки и сбыта (`BuildingPanel.lua`): перевозчик, склад опта, грузы в пути.
pub fn delivery(
    out: &mut Vec<Line>,
    (country, game): (&Country, &Game),
    open: bool,
    at: UnitRef,
    unit: &Unit,
    city: CityId,
) {
    let company = game.company();
    let sales = unit.kind == UnitKind::Sales;
    let title = if sales {
        tr!("Перевозка со склада")
    } else {
        tr!("Доставка из других городов")
    };
    let goods = unit.product.map_or(tr!("товар не выбран"), |p| {
        p.def().name.to_string()
    });
    out.push(Line::Heading(crate::windows::pair(title, goods)));
    let fleets = game.world.open_fleets(country);
    let used = rules::haulier_for(country, company, &fleets.hauliers, unit.carrier, city);
    let describe = |h: &Haulier| {
        let (name, kind) = (game.haulier_name(country, h.id), h.kind.def().name);
        tr!(
            "{name} — {kind} · скорость {speed}",
            name,
            kind,
            speed = h.speed
        )
    };
    let price = match used.fare {
        Fare::Own => tr!("бесплатно"),
        Fare::Share(share) => tr!("цена ×{share}", share = num(share, 2)),
        Fare::Tariff { per_km, per_kg } => tr!(
            "{per_km}/км + {per_kg}/кг",
            per_km = di_lang::price(per_km, 3),
            per_kg = di_lang::price(per_kg, 3)
        ),
    };
    out.push(Line::Button(
        tr!(
            "Перевозчик: {haulier} · {price}  (сменить)",
            haulier = describe(&used),
            price
        ),
        Action::Carriers(at),
        if open { Tone::Chosen } else { Tone::Plain },
    ));
    if open {
        let local = country.city(city).hauliers.iter().map(|h| h.haulier);
        let own = rules::own_hauliers(country, company, city);
        let hired = fleets.hauliers.iter().zip(&fleets.free).filter(|(h, _)| {
            let foreign = matches!(h.id, HaulierId::Hired { owner, .. } if owner != game.player);
            foreign && h.city == city
        });
        let options = local.chain(own).map(|h| (h, 0.0));
        for (h, free) in options.chain(hired.map(|(h, free)| (*h, *free))) {
            let price = match h.fare {
                Fare::Own => tr!("бесплатно (бензин и машины — ваши)"),
                Fare::Share(share) => tr!("цена ×{share}", share = num(share, 2)),
                Fare::Tariff { per_km, per_kg } => tr!(
                    "{per_km}/км на машину + {per_kg}/кг · сегодня ещё до {free} шт.",
                    per_km = di_lang::price(per_km, 3),
                    per_kg = di_lang::price(per_kg, 3),
                    free = free.max(0.0).floor()
                ),
            };
            let chosen = h.id == used.id;
            out.push(Line::Button(
                format!(
                    "{}{} · {price}",
                    if chosen { "• " } else { "" },
                    describe(&h)
                ),
                Action::Carrier(at, h.id),
                if chosen { Tone::Chosen } else { Tone::Plain },
            ));
        }
        out.push(Line::Note(tr!(
            "Свой автопарк — здание «Транспортная компания» в этом городе."
        )));
    }
    if sales {
        let mul = rules::warehouse_mul(unit.qualification);
        let (stats, studied) = (&company.stats, &company.studied);
        let kind = unit.kind;
        let effort = company
            .building(at.building)
            .map_or(0.0, |b| b.effort(unit));
        let cap = kind.effective_capacity(unit.level, unit.product, effort, stats, studied);
        out.push(Line::Note(tr!(
            "Склад: до {amount} шт. (+{bonus}% от квалификации) · грузы со склада едут быстрее ×{speed}",
            amount = (cap * STOCK_DAYS * mul).floor(),
            bonus = num((mul - 1.0) * 100.0, 0),
            speed = num(mul, 2)
        )));
    }
    let mut incoming: Vec<_> = company.shipments.iter().filter(|s| s.to == at).collect();
    if incoming.is_empty() {
        return;
    }
    // свой рейс — первым, чтобы отказ всегда был на виду
    incoming.sort_by_key(|s| (!s.driving, s.arrives));
    out.push(Line::Text(tr!(
        "Грузы в пути ({count})",
        count = incoming.len()
    )));
    for s in incoming.iter().take(SHIPMENTS) {
        let when = match s.arrives.saturating_sub(company.day) {
            _ if s.driving => tr!("везёте сами"),
            0 => tr!("прибывает"),
            left => tr!("через {left} дн.", left),
        };
        out.push(Line::Note(tr!(
            "{product} ×{amount} · из {city} · {vehicle} {haulier} · {cost} · {when}",
            product = s.product.def().name,
            amount = s.lot.amount.floor(),
            city = &country.city(s.from_city).name,
            vehicle = s.kind.def().name,
            haulier = game.haulier_name(country, s.haulier),
            cost = money(s.cost),
            when
        )));
        out.push(if s.driving {
            Line::Button(
                tr!("Отказаться: пусть везёт перевозчик"),
                Action::StopDrive,
                Tone::Danger,
            )
        } else {
            Line::Button(
                tr!(
                    "Повезти самому (премия ≈ {pay})",
                    pay = money(s.drive_pay())
                ),
                Action::Drive(s.id),
                Tone::Go,
            )
        });
    }
    if incoming.len() > SHIPMENTS {
        out.push(Line::Note(tr!(
            "… и ещё {count}",
            count = incoming.len() - SHIPMENTS
        )));
    }
}

/// Автопарк (`BuildingPanel.lua`): машины, бензин, приём заказов и тарифы.
pub fn fleet(out: &mut Vec<Line>, company: &Company, at: UnitRef, unit: &Unit) {
    out.push(Line::Heading(tr!("Автопарк")));
    let carrier = unit.product.and_then(|p| Carrier::from_key(p.key()));
    if let (Some(product), Some(carrier)) = (unit.product, carrier) {
        let cars = unit.stock.amount(product).floor();
        out.push(Line::Text(tr!(
            "Машин: {cars} · за день увезут {capacity} шт. (сегодня занято {used}) · бензин: {fuel}",
            cars,
            capacity = cars * carrier.def().cap,
            used = unit.used.floor(),
            fuel = unit.stock.amount(Product::Fuel).floor()
        )));
    }
    out.push(Line::Note(
        tr!("Ваши закупка и сбыт этого города возят этим автопарком без платы. Тариф платят другие компании."),
    ));
    let rental = unit.rental;
    let (label, tone) = if rental.open {
        (tr!("Заказы других компаний: принимаем"), Tone::Chosen)
    } else {
        (tr!("Заказы других компаний: не принимаем"), Tone::Plain)
    };
    out.push(Line::Button(
        label,
        Action::OpenFleet(at, !rental.open),
        tone,
    ));
    for (part, title, value, max) in [
        (
            TariffPart::Km,
            tr!("$ за км на машину"),
            rental.per_km,
            FREIGHT_KM.max,
        ),
        (
            TariffPart::Kg,
            tr!("$ за кг груза"),
            rental.per_kg,
            FREIGHT_KG.max,
        ),
    ] {
        out.push(Line::Field(
            format!("{title} (0–{max})"),
            Field::Tariff(at, part),
            format!("{value}"),
        ));
    }
    let kg = 200.0 * Product::Wheat.def().kg;
    out.push(Line::Note(tr!("Пример: 200 шт. пшеницы ({kg} кг) на 300 км одной машиной — {price}. Комиссия {fee}%, бензин на рейсы — из запаса автопарка.", kg, price = money(300.0 * rental.per_km + kg * rental.per_kg), fee = num(FREIGHT_FEE * 100.0, 0))));
    let income = &company.freight;
    if income.trips > 0 {
        out.push(Line::Text(tr!(
            "Заработано на перевозках: {earned} · {trips} рейсов · {kg} кг",
            earned = money(income.earned),
            trips = income.trips,
            kg = income.kg.floor()
        )));
    }
}

/// Игрок закончил вводить тариф: пределы проверяет экономика.
pub fn tariff(typed: &Typed) -> Option<Result<Command, Phrase>> {
    let Field::Tariff(at, part) = typed.field else {
        return None;
    };
    typed.done.then(|| {
        let value = lines::number(&typed.text)?;
        Ok(Command::Unit(at, UnitAction::Tariff(part, value)))
    })
}

fn tariffs(
    mut messages: MessageReader<Typed>,
    mut panel: ResMut<Panel>,
    session: Option<Res<Session>>,
    mut cues: MessageWriter<Cue>,
) {
    for typed in messages.read() {
        match (tariff(typed), &session) {
            (Some(Ok(command)), Some(session)) => {
                session.send(command);
                panel.waiting = true;
            }
            (Some(Err(e)), _) => {
                panel.status = Some(Err(e));
                cues.write(Cue::Error);
            }
            _ => {}
        }
    }
}

/// Выполнить действие панели; команды экономике уходят в `send`.
pub fn act(
    action: Action,
    panel: &mut Panel,
    map: &mut MapView,
    style_count: impl Fn(Building) -> usize,
    mut send: impl FnMut(Command),
) {
    // слой меняется и без выбранной клетки
    if let Action::Layer(layer) = action {
        map.layer = layer;
        return;
    }
    let Some(plot) = map.selected else { return };
    match action {
        Action::Tab(tab) => {
            panel.tab = tab;
            panel.page = 0;
        }
        Action::Filter(sector) => {
            panel.sector = sector;
            panel.page = 0;
        }
        Action::Page(page) => panel.page = page,
        Action::Pick(picker) => panel.picker = Some(picker),
        Action::Turn(dir) => {
            if let Some(pk) = &mut panel.picker {
                let n = style_count(pk.kind).max(1) as i32;
                pk.index = (i32::from(pk.index) + i32::from(dir)).rem_euclid(n) as u8;
            }
        }
        Action::Confirm => {
            if let Some(pk) = panel.picker.take() {
                let style = pk.index;
                send(match pk.act {
                    Act::Build => Command::Build {
                        plot,
                        kind: pk.kind,
                        style,
                    },
                    Act::Template(key) => Command::BuildTemplate {
                        plot,
                        key: key.into(),
                        style,
                    },
                    Act::SetStyle(id) => Command::SetStyle(id, style),
                });
                panel.waiting = true;
            }
        }
        Action::Cancel => {
            panel.picker = None;
            panel.fitting = None;
        }
        Action::Fit(fitting) => {
            panel.fitting = Some(fitting);
            panel.status = None;
        }
        Action::Wear { everywhere } => {
            if let Some(Fitting { kind, look, .. }) = panel.fitting {
                let target = (!everywhere).then_some(kind);
                // премиум есть только у своего вида зданий, остальным достаётся украшение
                let premium = matches!(look.skin, Some(Skin::Premium(_)));
                send(Command::Wear(target.or(premium.then_some(kind)), look.skin));
                send(Command::Decorate(target, look.decor));
            }
        }
        Action::Enter(id) => {
            send(Command::Enter(id));
            map.teleport = Some(di_core::command::Location::Inside {
                building: id,
                station: None,
            });
        }
        Action::AddFloor(id) => {
            send(Command::AddFloor(id));
            panel.waiting = true;
        }
        Action::OpenFleet(at, open) => {
            send(Command::Unit(at, UnitAction::OpenFleet(open)));
            panel.waiting = true;
        }
        Action::Carriers(at) => {
            panel.carriers = (panel.carriers != Some(at)).then_some(at);
        }
        Action::Carrier(at, id) => {
            panel.carriers = None;
            send(Command::Unit(at, UnitAction::Carrier(id)));
            panel.waiting = true;
        }
        Action::Drive(id) => {
            send(Command::Drive(id));
            panel.waiting = true;
        }
        Action::StopDrive => {
            send(Command::StopDrive);
            panel.waiting = true;
        }
        Action::Demolish(id) => {
            if panel.confirm == Some(id) {
                panel.confirm = None;
                send(Command::Demolish(id));
                panel.waiting = true;
            } else {
                panel.confirm = Some(id);
            }
        }
        // окном «Бизнес» распоряжается `buttons`
        Action::Manage(_) | Action::Layer(_) => {}
    }
}

// ---------------------------------------------------------------------------
// Вид панели
// ---------------------------------------------------------------------------

/// Ширина панели и столбца отраслей.
const PANEL_WIDTH: f32 = 390.0;
const FILTERS_WIDTH: f32 = 204.0;

impl Line {
    /// Строка для рисования; столбец отраслей рисуется отдельно.
    pub fn view(self) -> Option<lines::Line<Action>> {
        Some(match self {
            Self::Title(t) => lines::Line::Title(t),
            // заголовки в панели — только о перевозках
            Self::Heading(t) => {
                lines::Line::Sticker(Sticker::Truck, Box::new(lines::Line::Heading(t)))
            }
            Self::Note(t) => lines::Line::Note(t),
            Self::Text(t) => lines::Line::Text(t),
            Self::Button(t, action, tone) => lines::Line::Button(t, action, tone),
            Self::Row(items) => lines::Line::Row(items),
            Self::Field(label, field, value) => lines::Line::Field {
                label,
                field,
                value,
                presets: Vec::new(),
            },
            Self::Filters(_) => return None,
        })
    }
}

#[derive(Component)]
struct PanelRoot;

#[derive(Component)]
struct FilterRoot;

#[derive(Component)]
struct LayerBar;

#[derive(Component)]
struct Legend;

#[derive(Component)]
struct Hint;

fn spawn_ui(mut commands: Commands, assets: Res<AssetServer>) {
    let font = &assets.load("fonts/FiraSans-Bold.ttf");
    let top = px(crate::hud::HEIGHT + 12.0);
    commands.spawn((
        PanelRoot,
        Node {
            right: px(14),
            top,
            width: px(PANEL_WIDTH),
            max_height: percent(78),
            overflow: Overflow::scroll_y(),
            ..card_node()
        },
        card(),
        Scrolls,
        ScrollPosition::default(),
        GlobalZIndex(10),
        Visibility::Hidden,
    ));
    commands.spawn((
        FilterRoot,
        Node {
            right: px(14.0 + PANEL_WIDTH + 10.0),
            top,
            width: px(FILTERS_WIDTH),
            padding: UiRect::all(px(10)),
            row_gap: px(4),
            ..card_node()
        },
        card(),
        GlobalZIndex(10),
        Visibility::Hidden,
    ));
    commands.spawn((
        LayerBar,
        Node {
            left: px(14),
            bottom: px(40),
            width: px(570),
            flex_direction: FlexDirection::Row,
            column_gap: px(5),
            padding: UiRect::all(px(8)),
            ..card_node()
        },
        card(),
        GlobalZIndex(10),
        Visibility::Hidden,
    ));
    commands.spawn((
        Legend,
        Text::default(),
        TextFont::from_font_size(13.0).with_font(font.clone()),
        TextColor(LIGHT),
        Node {
            left: px(14),
            bottom: px(104),
            width: px(570),
            padding: UiRect::axes(px(12), px(8)),
            ..card_node()
        },
        card(),
        Pickable::IGNORE,
        GlobalZIndex(10),
        Visibility::Hidden,
    ));
    commands.spawn((
        Hint,
        said(Key("ЛКМ — клетка   ·   2×ЛКМ — телепорт   ·   WASD — двигать   ·   колесо — масштаб   ·   L — слой   ·   M — к персонажу")),
        TextFont::from_font_size(13.0).with_font(font.clone()),
        TextColor(LIGHT),
        TextLayout::justify(Justify::Center),
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            right: px(0),
            bottom: px(0),
            height: px(30),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border: UiRect::top(px(1)),
            ..default()
        },
        BackgroundColor(INK),
        BorderColor::all(EDGE),
        GlobalZIndex(10),
        Visibility::Hidden,
    ));
}

/// Esc — отменить выбор вида или снять выбор клетки; стрелки листают виды.
fn keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut panel: ResMut<Panel>,
    mut map: ResMut<MapView>,
    assets: Option<Res<CityAssets>>,
) {
    if !map.active {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        if panel.picker.is_some() || panel.fitting.is_some() {
            panel.picker = None;
            panel.fitting = None;
        } else {
            map.selected = None;
        }
    }
    let turn = if keys.just_pressed(KeyCode::ArrowLeft) {
        -1
    } else if keys.just_pressed(KeyCode::ArrowRight) {
        1
    } else {
        return;
    };
    if let Some(assets) = assets {
        let count = |k: Building| assets.catalog.for_building(k.key()).len();
        act(Action::Turn(turn), &mut panel, &mut map, count, |_| {});
    }
}

fn buttons(
    mut clicks: MessageReader<PointerClick>,
    targets: Query<&Press<Action>>,
    mut panel: ResMut<Panel>,
    mut map: ResMut<MapView>,
    assets: Option<Res<CityAssets>>,
    session: Option<Res<Session>>,
    mut windows: ResMut<crate::windows::Windows>,
) {
    for click in clicks.read() {
        let Ok(Press(action)) = targets.get(click.entity) else {
            continue;
        };
        if let Action::Manage(id) = action {
            windows.manage(*id);
            continue;
        }
        let Some(assets) = &assets else { continue };
        let count = |k: Building| assets.catalog.for_building(k.key()).len();
        let send = |c: Command| {
            if let Some(session) = &session {
                session.send(c);
            }
        };
        act(action.clone(), &mut panel, &mut map, count, send);
    }
}

/// Ответ на свою команду показывается в панели.
fn replies(mut replies: MessageReader<ActionReply>, mut panel: ResMut<Panel>) {
    for reply in replies.read() {
        if panel.waiting {
            panel.waiting = false;
            panel.status = Some(reply.0.clone());
        }
    }
}

type Roots<'w, 's> = (
    Single<'w, 's, (Entity, &'static mut Visibility, &'static mut ScrollPosition), With<PanelRoot>>,
    Single<'w, 's, (Entity, &'static mut Visibility), (With<FilterRoot>, Without<PanelRoot>)>,
);

/// Нарисованный отбор: отрасли с числом зданий, выбранная и язык.
type Filtered = (Vec<(Sector, usize)>, Sector, Lang);

/// Перерисовать панель, только если её содержимое изменилось.
#[allow(clippy::too_many_arguments)]
fn refresh(
    mut commands: Commands,
    map: Res<MapView>,
    mut panel: ResMut<Panel>,
    current: Res<Current>,
    country: Option<Res<GameCountry>>,
    assets: Option<Res<CityAssets>>,
    (root, filters): Roots,
    font: Option<Res<UiFont>>,
    mut live: Live<Action>,
    mut shown: Local<Shown<Action>>,
    mut filtered: Local<Filtered>,
) {
    let Some(font) = font else { return };
    let font = &font.0;
    let (root, mut visibility, mut scroll) = root.into_inner();
    let (filter_root, mut filter_visibility) = filters.into_inner();
    let lines = match (
        map.selected.filter(|_| map.active),
        &current.0,
        &country,
        &assets,
    ) {
        (Some(plot), Some(snapshot), Some(country), Some(assets)) => {
            let here = (plot, standing(snapshot.game.company(), plot).map(|b| b.id));
            if panel.shown != Some(here) {
                if panel.shown.is_none_or(|(p, _)| p != plot) {
                    panel.picker = None;
                    panel.status = None;
                    panel.page = 0;
                }
                panel.shown = Some(here);
                panel.fitting = None;
                panel.confirm = None;
                panel.carriers = None;
                scroll.0 = Vec2::ZERO;
            }
            let cx = Context {
                country: &country.0,
                game: &snapshot.game,
                catalog: &assets.catalog,
                plot,
            };
            let mut lines = contents(&cx, &panel);
            match &panel.status {
                Some(Ok(text)) => lines.push(Line::Note(text.clone().to_string())),
                Some(Err(text)) => lines.push(Line::Text(tr!("Не вышло: {reason}", reason = text))),
                None => {}
            }
            lines
        }
        _ => {
            panel.shown = None;
            panel.picker = None;
            panel.fitting = None;
            Vec::new()
        }
    };
    let counts = lines.iter().find_map(|l| match l {
        Line::Filters(c) => Some(c.clone()),
        _ => None,
    });
    visibility.set_if_neq(if lines.is_empty() {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    });
    filter_visibility.set_if_neq(if counts.is_some() {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    let counts = counts.unwrap_or_default();
    let lines = lines.into_iter().filter_map(Line::view).collect();
    lines::draw(&mut commands, root, font, lines, &mut shown, &mut live);
    let key = (counts, panel.sector, di_lang::current());
    if *filtered == key {
        return;
    }
    let counts = &key.0;
    commands.entity(filter_root).despawn_children();
    commands.entity(filter_root).with_children(|p| {
        p.spawn((text(font, tr!("ОТРАСЛЬ"), 11., LIGHT), Node::default()));
        for &(sector, count) in counts {
            let name = Sector::LIST
                .iter()
                .find(|(s, _)| *s == sector)
                .map_or(Key(""), |(_, n)| *n);
            let color = if sector == panel.sector {
                GOLD
            } else if count == 0 {
                OFF
            } else {
                CELL
            };
            button(
                p,
                font,
                format!("{name}   {count}"),
                color,
                Press(Action::Filter(sector)),
            );
        }
    });
    *filtered = key;
}

/// Слои, легенда и подсказка видны только на карте; кнопки слоёв перестраиваются при смене слоя.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn show_bars(
    mut commands: Commands,
    map: Res<MapView>,
    font: Option<Res<UiFont>>,
    mut bars: Query<&mut Visibility, Or<(With<LayerBar>, With<Hint>)>>,
    bar: Single<Entity, With<LayerBar>>,
    mut legend: Single<
        (&mut Text, &mut Visibility),
        (With<Legend>, Without<LayerBar>, Without<Hint>),
    >,
    mut drawn: Local<Option<(Layer, di_lang::Lang)>>,
) {
    let wanted = if map.active {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut visibility in &mut bars {
        visibility.set_if_neq(wanted);
    }
    let (text, visibility) = &mut *legend;
    let legend_text = map.layer.legend();
    text.set_if_neq(Text(legend_text.to_string()));
    visibility.set_if_neq(if map.active && !legend_text.ru().is_empty() {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    let Some(font) = font else { return };
    let now = Some((map.layer, di_lang::current()));
    if *drawn == now {
        return;
    }
    *drawn = now;
    commands.entity(*bar).despawn_children();
    commands.entity(*bar).with_children(|p| {
        for layer in Layer::ALL {
            let color = if layer == map.layer { GOLD } else { CELL };
            button(p, &font.0, layer.name(), color, Press(Action::Layer(layer)));
        }
    });
}

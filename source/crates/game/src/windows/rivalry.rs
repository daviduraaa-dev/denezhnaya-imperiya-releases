//! Соперники: крупные карточки событий (разорение, поглощение, скупка), окно скупки вашей компании,
//! экраны победы и разорения и вкладка сводок «Соперники». Правила — в `di_core::rivalry`.
//!
//! Карточки идут по очереди и щелчкам не мешают. Окна ставят игру на паузу, как ивент: это делает
//! [`super::event`].

use std::collections::VecDeque;

use bevy::prelude::*;
use di_core::{
    Command, CompanyId, CompanyStage, Game,
    command::Finance,
    finance::{BANKRUPT_CASH, Stock},
    rivalry::{BID_DAYS, BLOCK, Ending, Happening, Recap, Story, part},
};
use di_lang::{Lang, Phrase, num, phrase, tr};

use super::{Action, Contents, Line, WindowSystems, Windows, event, exchange};
use crate::city::simulation::{ActionReply, Current, Session};
use crate::lines::{self, GREEN, Live, PINK, Shown, Tone, date, money};
use crate::sound::Cue;
use crate::stickers::Sticker;
use crate::widgets::{GOLD, LIGHT, UiFont, card, card_node, text};

/// Сколько секунд карточка на экране; если ждут другие — меньше.
const LIFE: f32 = 9.0;
const HURRY: f32 = 5.0;
/// Больше карточек не ждёт: старые остаются в новостях.
const QUEUE: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    /// Открыть окно скупки.
    Show,
    /// Отбиться от скупки.
    Repel,
    /// Открыть банк: вклады, кредиты и бумаги, которые можно продать.
    Bank,
    /// Отложить окно скупки.
    Later,
    /// Закрыть итоги и играть дальше.
    Continue,
    /// Сохранить партию и выйти в меню.
    Menu,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// День, когда объявлена скупка, окно которой открыто.
    bid: Option<u32>,
    /// Скупка, окно которой уже выскакивало.
    seen: Option<u32>,
    /// Итоги, которые ждут кнопки «Продолжить».
    recap: Option<Recap>,
    /// Итоги, которые игрок уже закрыл: снимок партии узнаёт об этом чуть позже.
    done: Option<Recap>,
    refusal: Option<Phrase>,
    sent: bool,
    /// Окно открыл сам игрок: его пауза остаётся.
    by_hand: bool,
}

impl State {
    pub fn is_open(&self) -> bool {
        self.bid.is_some() || self.recap.is_some()
    }

    /// Окно открыл сам игрок, а не событие.
    pub fn by_hand(&self) -> bool {
        self.by_hand && self.recap.is_none()
    }

    /// Esc закрывает окно скупки; итоги закрывает только кнопка.
    pub fn later(&mut self) {
        self.bid = None;
    }

    pub fn act(&mut self, deed: Deed) -> Option<Command> {
        match deed {
            Deed::Show => (self.bid, self.by_hand) = (self.seen, true),
            Deed::Later | Deed::Bank => self.later(),
            Deed::Repel if !self.sent => {
                self.sent = true;
                self.refusal = None;
                return Some(Command::Finance(Finance::Repel));
            }
            Deed::Continue | Deed::Menu => {
                self.done = self.recap.take();
                return Some(Command::Continue);
            }
            Deed::Repel => {}
        }
        None
    }

    fn follow(&mut self, game: &Game) {
        let rivalry = &game.world.rivalry;
        let now = rivalry.against(game.player).map(|b| b.started);
        if now.is_none() || self.bid.is_some_and(|b| Some(b) != now) {
            self.bid = None;
            self.sent = false;
        }
        if self.seen != now {
            (self.seen, self.bid, self.by_hand) = (now, now, false);
            self.refusal = None;
        }
        let recap = rivalry.recap(game.player).cloned();
        if recap.is_none() {
            self.done = None;
        }
        self.recap = recap.filter(|r| self.done.as_ref() != Some(r));
    }
}

/// Дней до конца скупки компании игрока — для кнопки слева.
pub fn waiting(game: &Game) -> Option<u32> {
    let bid = game.world.rivalry.against(game.player)?;
    Some(bid.ends.saturating_sub(game.world.cities.day))
}

fn button(label: String, deed: Deed, tone: Tone) -> Line {
    Line::Button(label, Action::Rivalry(deed), tone)
}

fn percent(count: u32) -> String {
    // ровные 25% — без лишнего нуля
    let digits = u8::from(!count.is_multiple_of(10_000));
    di_lang::percent(part(count), digits).to_string()
}

/// Кто скупает вашу компанию и как отбиться.
fn defence(game: &Game, state: &State) -> Vec<Line> {
    let world = &game.world;
    let (Some(bid), Some(cost)) = (
        world.rivalry.against(game.player),
        world.repel_cost(game.player),
    ) else {
        return Vec::new();
    };
    let by = &world.companies[bid.bidder.index()];
    let held = by.portfolio.held(Stock::Public(game.player));
    let left = waiting(game).unwrap_or(0);
    let cash = game.company().cash;
    let mut out = vec![
        Line::Hero(
            "stocks",
            [
                tr!("ВНИМАНИЕ"),
                tr!("Вашу компанию скупают"),
                tr!("Покупатель — «{company}»", company = &by.name),
            ],
        ),
        Line::Text(tr!(
            "У покупателя {share} ваших акций. За остальные он уже внёс деньги: {price} за акцию.",
            share = percent(held),
            price = di_core::finance::px(bid.price)
        )),
        Line::Bad(tr!(
            "Если не отбиться, через {time} компания со всеми зданиями и деньгами перейдёт ему.",
            time = event::days(left)
        )),
        Line::Tiles(vec![
            (money(cost).to_string(), tr!("выкуп пакета"), GOLD),
            (
                money(cash).to_string(),
                tr!("у вас на счёте"),
                if cash >= cost { GREEN } else { PINK },
            ),
            (event::days(left), tr!("осталось"), LIGHT),
        ]),
    ];
    let tone = if cash >= cost { Tone::Go } else { Tone::Plain };
    let label = tr!("Отбиться за {sum}", sum = money(cost));
    out.push(button(label, Deed::Repel, tone));
    if cash < cost {
        out.push(Line::Note(tr!(
            "Деньги можно собрать: закрыть вклады, продать бумаги или здания, взять кредит."
        )));
    }
    if let Some(refusal) = &state.refusal {
        out.push(Line::Bad(tr!("Не вышло: {reason}", reason = refusal)));
    }
    out.push(button(
        tr!("Открыть банк и биржу"),
        Deed::Bank,
        Tone::Template,
    ));
    out.push(Line::Note(tr!(
        "Отбившись, вы вернёте свои акции, и год вашу компанию никто не тронет."
    )));
    out.push(button(tr!("Решить позже"), Deed::Later, Tone::Plain));
    out
}

/// Экран победы, разорения или поглощения компании игрока.
fn summary(game: &Game, recap: &Recap) -> Vec<Line> {
    let world = &game.world;
    let years = num(f64::from(recap.lived) / 360.0, 1).comma().short();
    let mut out = Vec::new();
    let mut tiles = vec![
        (years.to_string(), tr!("лет в деле"), LIGHT),
        (
            num(recap.built, 0).to_string(),
            tr!("построено зданий"),
            LIGHT,
        ),
    ];
    match &recap.ending {
        Ending::Victory => {
            out.push(Line::Hero(
                "company",
                [
                    tr!("ПОБЕДА"),
                    tr!("Соперников не осталось"),
                    tr!("Денежная империя построена"),
                ],
            ));
            let taken: Vec<_> = world.rivalry.absorbed_by(recap.company).collect();
            let rest = world.rivalry.fates.len() - taken.len();
            tiles.insert(0, (money(recap.worth).to_string(), tr!("капитал"), GREEN));
            tiles.push((taken.len().to_string(), tr!("поглощено вами"), GOLD));
            out.push(Line::Tiles(tiles));
            let names = taken
                .iter()
                .map(|id| world.companies[id.index()].name.to_string());
            out.push(Line::Text(super::pair(
                tr!("Вы поглотили"),
                names.collect::<Vec<_>>().join(", "),
            )));
            if rest > 0 {
                out.push(Line::Note(tr!(
                    "Ещё {n} {n|соперник|соперника|соперников} разорились или достались другим.",
                    n = rest
                )));
            }
            out.push(Line::Note(tr!(
                "Можно играть дальше: со временем крупные корпорации построят свои предприятия и станут новыми соперниками."
            )));
            out.push(button(tr!("Продолжить игру"), Deed::Continue, Tone::Go));
        }
        Ending::Ruined => {
            out.push(Line::Hero(
                "bank",
                [
                    tr!("РАЗОРЕНИЕ"),
                    tr!("Ваша компания закрыта"),
                    tr!("Имущество продано за долги"),
                ],
            ));
            tiles.push((money(recap.debt).to_string(), tr!("долг банкам"), PINK));
            out.push(Line::Tiles(tiles));
            out.push(Line::Text(tr!(
                "Начать заново можно в этой же партии: с {sum} и низким кредитным рейтингом. Соперники остаются на своих местах.",
                sum = money(game.company().cash.max(BANKRUPT_CASH))
            )));
            out.push(button(tr!("Начать заново"), Deed::Continue, Tone::Go));
        }
        Ending::Absorbed(by, paid) => {
            out.push(Line::Hero(
                "stocks",
                [
                    tr!("КОМПАНИЯ ПОГЛОЩЕНА"),
                    tr!("Её забрала «{company}»", company = by),
                    tr!("Здания, деньги и долги перешли новому владельцу"),
                ],
            ));
            tiles.push((money(*paid).to_string(), tr!("вам за акции"), GREEN));
            out.push(Line::Tiles(tiles));
            out.push(Line::Text(tr!(
                "Начать заново можно в этой же партии на вырученные деньги."
            )));
            out.push(button(tr!("Начать заново"), Deed::Continue, Tone::Go));
        }
    }
    out.push(button(tr!("В главное меню"), Deed::Menu, Tone::Plain));
    out
}

pub fn contents(game: &Game, state: &State) -> Vec<Line> {
    match &state.recap {
        Some(recap) => summary(game, recap),
        None => defence(game, state),
    }
}

/// Поглощение чужого АО: раздел страницы бумаги.
pub fn takeover(game: &Game, target: CompanyId) -> Vec<Line> {
    let world = &game.world;
    let mut out = vec![Line::Sticker(
        Sticker::Briefcase,
        Box::new(Line::Heading(tr!("Поглотить компанию"))),
    )];
    if let Some(bid) = world.rivalry.against(target) {
        out.push(if bid.bidder == game.player {
            Line::Good(tr!(
                "Вы скупаете её по {price} за акцию. Решится {day}.",
                price = di_core::finance::px(bid.price),
                day = date(bid.ends)
            ))
        } else {
            Line::Note(tr!(
                "Её уже скупает «{company}», решится {day}.",
                company = &world.companies[bid.bidder.index()].name,
                day = date(bid.ends)
            ))
        });
        return out;
    }
    out.push(Line::Note(tr!(
        "Нужен пакет от {share} и деньги за все остальные акции. Через {days} дней здания, деньги и долги компании станут вашими, если владелец не выкупит ваш пакет по той же цене.",
        share = percent(BLOCK),
        days = BID_DAYS
    )));
    let held = game.company().portfolio.held(Stock::Public(target));
    let least = world.least_bid(target);
    let rest = |extra: f64| money(f64::from(di_core::finance::SHARES - held) * least * extra);
    out.push(Line::Text(tr!(
        "У вас {share} · цена от {price} · за остальные акции {sum}",
        share = percent(held),
        price = di_core::finance::px(least),
        sum = rest(1.0)
    )));
    match world.check_bid(game.player, target) {
        Err(why) => out.push(Line::Bad(why.to_string())),
        Ok(()) => {
            let bid = |extra: u32| {
                let sum = rest(1.0 + f64::from(extra) / 100.0);
                let label = if extra == 0 {
                    tr!("Скупить за {sum}", sum)
                } else {
                    tr!("Дороже на {extra}% · {sum}", extra, sum)
                };
                let deed = exchange::Deed::Trade(exchange::Trade::Bid(target, extra));
                (label, Action::Exchange(deed), Tone::Go)
            };
            out.push(Line::Row(vec![bid(0), bid(50)]));
            out.push(Line::Row(vec![bid(150), bid(400)]));
            out.push(Line::Note(tr!(
                "Чем выше цена, тем дороже владельцу отбиться. Отозвать скупку нельзя."
            )));
        }
    }
    out
}

/// Вкладка сводок: кто остался и что нужно для победы.
pub fn rivals(game: &Game) -> Contents {
    let world = &game.world;
    let mut bots: Vec<_> = world.bots.iter().collect();
    bots.sort_by(|a, b| {
        let worth = |c: CompanyId| world.net_worth(c);
        worth(b.company).total_cmp(&worth(a.company))
    });
    let mut left = vec![Line::Heading(tr!(
        "Соперников осталось: {n}",
        n = bots.len()
    ))];
    if bots.is_empty() {
        left.push(Line::Note(tr!("Сейчас соперников нет.")));
    }
    for bot in bots {
        let c = &world.companies[bot.company.index()];
        let mut words = tr!(
            "{company} · {stage}\nкапитал {worth} · зданий {buildings}",
            company = &c.name,
            stage = c.stage.def().name,
            worth = money(world.net_worth(bot.company)),
            buildings = c.buildings.len()
        );
        let mut buttons = Vec::new();
        if c.stage == CompanyStage::Public {
            let held = game.company().portfolio.held(Stock::Public(bot.company));
            if held > 0 {
                words += &tr!(" · у вас {share} акций", share = percent(held));
            }
            let deed = exchange::Deed::Select(Stock::Public(bot.company));
            buttons.push((tr!("Акции"), Action::Exchange(deed), Tone::Plain));
        }
        left.push(Line::Entry(words, buttons));
    }
    let mut right = vec![
        Line::Heading(tr!("Как победить")),
        Line::Text(tr!(
            "Победа — когда соперников не осталось и хотя бы одного поглотили вы. Кто разорился или достался другому, победе не мешает."
        )),
        Line::Text(tr!(
            "Поглотить можно компанию, которая стала АО. Купите от {share} её акций на бирже или предложите владельцу вложение, затем объявите скупку.",
            share = percent(BLOCK)
        )),
        Line::Text(tr!(
            "Вас тоже могут скупить. Пока ни у кого нет {share} ваших акций, это невозможно.",
            share = percent(BLOCK)
        )),
    ];
    if !game.seats.is_empty() {
        right.push(Line::Text(tr!(
            "В партии с друзьями побеждает каждый, кто сам поглотил хотя бы одного соперника."
        )));
    }
    if !world.rivalry.fates.is_empty() {
        right.push(Line::Heading(tr!("Кого уже нет")));
    }
    for fate in world.rivalry.fates.iter().rev() {
        let company = &world.companies[fate.company.index()].name;
        let day = di_lang::date(fate.day);
        right.push(Line::Text(match fate.by {
            Some(by) if by == game.player => {
                tr!("{day}: «{company}» — поглощена вами", day, company)
            }
            Some(by) => tr!(
                "{day}: «{company}» — поглощена «{by}»",
                day,
                company,
                by = &world.companies[by.index()].name
            ),
            None => tr!("{day}: «{company}» — разорилась", day, company),
        }));
    }
    Contents { left, right }
}

/// Крупная карточка события.
#[derive(Clone, Debug, PartialEq)]
struct Banner {
    title: Phrase,
    text: Phrase,
    sticker: Sticker,
    color: Color,
    cue: Cue,
}

/// Карточка для этого игрока; `None` — событие его не касается.
fn banner(story: &Happening, me: CompanyId) -> Option<Banner> {
    let (title, sticker, color, cue) = match &story.story {
        // свои итоги покажет экран
        Story::Ruined { company, .. } | Story::Absorbed { company, .. } if *company == me => {
            return None;
        }
        Story::Ruined { .. } => (phrase!("Соперник разорён"), Sticker::Coin, GOLD, Cue::Cash),
        Story::Absorbed { by, .. } if *by == me => (
            phrase!("Соперник поглощён"),
            Sticker::Briefcase,
            GREEN,
            Cue::Cash,
        ),
        Story::Absorbed { .. } => (phrase!("Поглощение"), Sticker::Briefcase, GOLD, Cue::Cash),
        Story::Bid { company, .. } if *company == me => (
            phrase!("Вашу компанию скупают"),
            Sticker::Chart,
            PINK,
            Cue::Error,
        ),
        Story::Repelled { by, company } if [*by, *company].contains(&me) => (
            phrase!("Скупка отбита"),
            Sticker::Chart,
            if *company == me { GREEN } else { PINK },
            Cue::Click,
        ),
        Story::Awakening(_) => (
            phrase!("Корпорация готовится к игре"),
            Sticker::Towers,
            GOLD,
            Cue::Click,
        ),
        Story::Grown { .. } => (phrase!("Новый соперник"), Sticker::Towers, GOLD, Cue::Build),
        Story::Danger { company, .. } if *company == me => (
            phrase!("Вам грозит разорение"),
            Sticker::Money,
            PINK,
            Cue::Error,
        ),
        Story::Won(who) if *who != me => (phrase!("ПОБЕДА"), Sticker::Briefcase, GOLD, Cue::Cash),
        // о скупках между соперниками хватит строки в новостях
        Story::Won(_) | Story::Danger { .. } | Story::Bid { .. } | Story::Repelled { .. } => {
            return None;
        }
    };
    Some(Banner {
        title,
        text: story.text.clone(),
        sticker,
        color,
        cue,
    })
}

/// Об этой новости скажет карточка или экран: в ленте сообщений она лишняя.
pub fn told(game: &Game, text: &Phrase) -> bool {
    let me = game.player;
    let mut stories = game.world.rivalry.stories.iter();
    stories.any(|s| {
        s.text == *text
            && (banner(s, me).is_some() || matches!(s.story, Story::Won(who) if who == me))
    })
}

/// Очередь карточек.
#[derive(Resource, Default)]
struct Queue {
    list: VecDeque<Banner>,
    /// Когда появилась первая.
    since: Option<f32>,
}

impl Queue {
    fn push(&mut self, banner: Banner) {
        // та, что на экране, остаётся
        if self.list.len() > QUEUE {
            self.list.remove(1);
        }
        self.list.push_back(banner);
    }

    /// Карточка на экране в эту секунду и признак, что она только что появилась.
    fn turn(&mut self, now: f32) -> (Option<&Banner>, bool) {
        let life = if self.list.len() > 1 { HURRY } else { LIFE };
        if self.since.is_some_and(|t| now - t >= life) {
            self.list.pop_front();
            self.since = None;
        }
        let fresh = self.since.is_none() && !self.list.is_empty();
        if fresh {
            self.since = Some(now);
        }
        (self.list.front(), fresh)
    }
}

pub struct RivalryPlugin;

impl Plugin for RivalryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Queue>()
            .add_systems(Startup, |mut commands: Commands| {
                event::modal(&mut commands, Shade, Body, 42);
            })
            .add_systems(
                Update,
                ((follow, draw).chain(), (announce, show).chain()).after(WindowSystems),
            );
    }
}

#[derive(Component)]
struct Shade;
#[derive(Component)]
struct Body;
#[derive(Component)]
struct Root;

pub(super) fn follow(
    mut windows: ResMut<Windows>,
    current: Res<Current>,
    mut replies: MessageReader<ActionReply>,
) {
    let refusal = replies.read().find_map(|r| r.0.clone().err());
    let Some(snapshot) = &current.0 else { return };
    let mut next = windows.rivalry.clone();
    if next.sent && refusal.is_some() {
        next.sent = false;
        next.refusal = refusal;
    }
    if current.is_changed() {
        next.follow(&snapshot.game);
    }
    if next != windows.rivalry {
        windows.rivalry = next;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    windows: Res<Windows>,
    current: Res<Current>,
    session: Option<Res<Session>>,
    font: Option<Res<UiFont>>,
    mut shade: Single<&mut Visibility, With<Shade>>,
    body: Single<(Entity, &mut ScrollPosition), With<Body>>,
    mut live: Live<Action>,
    mut shown: Local<Shown<Action>>,
) {
    let (Some(snapshot), Some(font), Some(_), true) =
        (&current.0, font, session, windows.rivalry.is_open())
    else {
        shade.set_if_neq(Visibility::Hidden);
        return;
    };
    let opened = shade.set_if_neq(Visibility::Inherited);
    if !(opened || current.is_changed() || windows.is_changed()) {
        return;
    }
    let (root, mut position) = body.into_inner();
    if opened {
        position.0 = Vec2::ZERO;
    }
    let lines = contents(&snapshot.game, &windows.rivalry);
    lines::draw(&mut commands, root, &font.0, lines, &mut shown, &mut live);
}

/// Новые события партии встают в очередь. Старые при открытии партии не повторяются.
fn announce(mut queue: ResMut<Queue>, current: Res<Current>, mut last: Local<Option<u32>>) {
    if !current.is_changed() {
        return;
    }
    let Some(snapshot) = &current.0 else {
        *last = None;
        *queue = Queue::default();
        return;
    };
    let game = &snapshot.game;
    let stories = &game.world.rivalry.stories;
    let newest = stories.last().map_or(0, |s| s.id);
    let seen = last.replace(newest).unwrap_or(newest);
    for story in stories.iter().filter(|s| s.id > seen) {
        if let Some(banner) = banner(story, game.player) {
            queue.push(banner);
        }
    }
}

fn show(
    mut commands: Commands,
    mut queue: ResMut<Queue>,
    font: Option<Res<UiFont>>,
    time: Res<Time<Real>>,
    old: Query<Entity, With<Root>>,
    mut cues: MessageWriter<Cue>,
    mut drawn: Local<(Option<Banner>, Lang)>,
) {
    let Some(font) = font else { return };
    let (banner, fresh) = queue.bypass_change_detection().turn(time.elapsed_secs());
    let next = (banner.cloned(), di_lang::current());
    if fresh && let Some(banner) = &next.0 {
        cues.write(banner.cue);
    }
    if *drawn == next {
        return;
    }
    for e in &old {
        commands.entity(e).despawn();
    }
    if let Some(b) = &next.0 {
        let font = &font.0;
        commands
            .spawn((
                Root,
                card(),
                // поверх окон, но щелчки проходят насквозь
                GlobalZIndex(29),
                Pickable::IGNORE,
                Node {
                    left: Val::Percent(50.0),
                    top: px(TOP),
                    width: px(660),
                    padding: UiRect::axes(px(22), px(16)),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: px(18),
                    ..card_node()
                },
                UiTransform::from_translation(Val2::percent(-50.0, 0.0)),
            ))
            .insert(BorderColor::all(b.color))
            .with_children(|p| {
                p.spawn((
                    b.sticker,
                    Pickable::IGNORE,
                    Node {
                        width: px(84),
                        height: px(84),
                        flex_shrink: 0.,
                        ..default()
                    },
                ));
                p.spawn((
                    Pickable::IGNORE,
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: px(6),
                        flex_grow: 1.,
                        flex_basis: px(0),
                        ..default()
                    },
                ))
                .with_children(|p| {
                    p.spawn(text(font, b.title.to_string().to_uppercase(), 28., b.color));
                    p.spawn(text(font, &b.text, 17., Color::WHITE));
                });
            });
    }
    *drawn = next;
}

/// Ниже строки наверху и ленты сообщений.
const TOP: f32 = crate::hud::HEIGHT + 120.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn note(n: u32) -> Banner {
        Banner {
            title: Phrase::raw(n.to_string()),
            text: Phrase::EMPTY,
            sticker: Sticker::Coin,
            color: GOLD,
            cue: Cue::Click,
        }
    }

    #[test]
    fn cards_wait_for_their_turn() {
        let mut queue = Queue::default();
        assert_eq!(queue.turn(0.0), (None, false));
        queue.push(note(1));
        assert_eq!(queue.turn(1.0), (Some(&note(1)), true));
        queue.push(note(2));
        assert_eq!(queue.turn(3.0), (Some(&note(1)), false));
        assert_eq!(queue.turn(6.5), (Some(&note(2)), true));
        assert_eq!(queue.turn(15.0), (Some(&note(2)), false));
        assert_eq!(queue.turn(16.0), (None, false));
        // наплыв: на экране остаётся первая, старые из ожидающих уступают место
        for n in 0..20 {
            queue.push(note(n));
        }
        assert_eq!(queue.turn(20.0).0, Some(&note(0)));
        assert_eq!(queue.list.len(), QUEUE + 1);
        assert_eq!(queue.list[1], note(15));
    }
}

//! Окно «Банк». Здесь — его биржевые разделы (`client/ExchangePanel.lua`): «Биржа» — список бумаг,
//! график, книга заявок, сделки, опционы и облигации, «Портфель» и «Компания». Биржа в стране одна.
//! «Банки» — в [`super::bank`], «Мои счета» и «Мой банк» — в [`super::accounts`].
//!
//! Здесь только содержимое: обычные функции без Bevy, их проверяют тесты.

use di_core::{
    Command, CompanyId, CompanyStage, Country, Game,
    command::Finance,
    finance::{
        BOND_TERMS, CONTROL, DEFAULT_PENALTY, MARGIN_SPREAD, OPTION_DAYS, OPTION_STRIKES,
        OptionKind, SHARES, Side, Stock, ofz_rate, px, volatility,
    },
    format::{date, money},
};

use super::{Action, Contents, Item, Line, accounts, bank};
use crate::lines::{Field, Tone};
use crate::quotes::{self, Look, Quotes, ZOOMS};
use crate::stickers::Sticker;

/// Разница цен самой биржи и оценки NPC-корпорации (`Market.SPREAD`).
const SPREAD: f64 = 0.01;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Banks,
    /// Вклады и кредиты компании.
    Accounts,
    /// Свой частный банк.
    Own,
    Market,
    Portfolio,
    Company,
}

#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub tab: Tab,
    pub bank: bank::State,
    pub stock: Option<Stock>,
    pub count: u32,
    /// `None` — последняя цена бумаги.
    pub price: Option<f64>,
    /// Сумма облигаций, вложения и погашения.
    pub amount: f64,
    pub look: Look,
    /// Масштаб графика, номер в [`ZOOMS`].
    pub zoom: usize,
    /// Доля вложения, %.
    pub stake: f64,
    /// Страйк опциона от цены, номер в [`OPTION_STRIKES`].
    pub strike: usize,
    pub ipo_count: u32,
    /// `None` — оценка компании.
    pub ipo_price: Option<f64>,
    /// Купон своих облигаций, %.
    pub coupon: f64,
}

impl Default for State {
    fn default() -> Self {
        Self {
            tab: Tab::default(),
            bank: bank::State::default(),
            stock: None,
            count: 100,
            price: None,
            amount: 10_000.0,
            look: Look::default(),
            zoom: 2,
            stake: 5.0,
            strike: 1,
            ipo_count: 100_000,
            ipo_price: None,
            coupon: 10.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Deed {
    Tab(Tab),
    Bank(bank::Deed),
    Account(accounts::Deed),
    Select(Stock),
    Strike(usize),
    Look(Look),
    /// Приблизить график, иначе отдалить.
    Zoom(bool),
    /// Быстрое значение поля.
    Set(Field, f64),
    /// Цена поля снова следует за рынком.
    MarketPrice,
    Trade(Trade),
}

/// Сделка: параметры берутся из полей окна в момент нажатия.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trade {
    Buy,
    Sell,
    Margin,
    Option(OptionKind, u32),
    BuyBond(CompanyId),
    Offer(CompanyId),
    BuyOfz(u32),
    /// Продать всё свободное чуть ниже рынка.
    SellAll(Stock),
    Cancel(u64),
    SellOfz(u64),
    CancelOffer(u64),
    RepayMargin,
    Ipo,
    Dividend(f64),
    Respond(u64, bool),
    Issue(u32),
    UpgradeStage,
}

impl State {
    /// Действие окна; сделка возвращается командой экономике.
    pub fn act(&mut self, deed: Deed, game: &Game) -> Option<Command> {
        match deed {
            Deed::Tab(tab) => self.tab = tab,
            Deed::Bank(deed) => self.bank.act(deed),
            Deed::Account(deed) => return self.bank.deal(deed).map(Command::Finance),
            Deed::Select(stock) => {
                self.stock = Some(stock);
                self.price = None;
            }
            Deed::Strike(i) => self.strike = i,
            Deed::Look(look) => self.look = look,
            Deed::Zoom(closer) => self.zoom(closer),
            Deed::MarketPrice => self.price = None,
            Deed::Set(field, value) => {
                let _ = self.enter(field, value);
            }
            Deed::Trade(trade) => return self.trade(trade, game).map(Command::Finance),
        }
        None
    }

    pub fn zoom(&mut self, closer: bool) {
        self.zoom = if closer {
            self.zoom.saturating_sub(1)
        } else {
            (self.zoom + 1).min(ZOOMS.len() - 1)
        };
    }

    /// Значение поля. Пределы сделки проверяет `core`, здесь — только смысл числа.
    pub fn enter(&mut self, field: Field, value: f64) -> Result<(), String> {
        if value <= 0.0 {
            return Err("Введите число больше нуля".into());
        }
        // лишнее отсекает приведение: миллиард акций останется отказом экономики
        let whole = value.floor() as u32;
        match field {
            Field::Shares => self.count = whole,
            Field::Price => self.price = Some(cents(value)),
            Field::Amount => self.amount = value.floor(),
            Field::BankAmount => self.bank.amount = value.floor(),
            Field::BankRate(at) => self.bank.rate = Some((at, value)),
            Field::Stake => self.stake = value,
            Field::IpoCount => self.ipo_count = whole,
            Field::IpoPrice => self.ipo_price = Some(cents(value)),
            Field::Coupon => self.coupon = value,
            // остальное вводится не в банке
            _ => {}
        }
        Ok(())
    }

    fn price(&self, game: &Game, stock: Stock) -> Option<f64> {
        let listing = game.world.exchange.listings.get(&stock)?;
        Some(self.price.unwrap_or(cents(listing.price)))
    }

    fn trade(&self, trade: Trade, game: &Game) -> Option<Finance> {
        let (count, amount) = (self.count, self.amount);
        let order = |side| {
            let stock = self.stock?;
            let price = self.price(game, stock)?;
            Some(Finance::Order(stock, side, count, price))
        };
        Some(match trade {
            Trade::Buy => order(Side::Buy)?,
            Trade::Sell => order(Side::Sell)?,
            Trade::Margin => {
                let stock = self.stock?;
                Finance::MarginBuy(stock, count, self.price(game, stock)?)
            }
            Trade::Option(kind, days) => {
                Finance::Option(self.stock?, kind, OPTION_STRIKES[self.strike], days, count)
            }
            Trade::BuyBond(issuer) => Finance::BuyBond(issuer, amount),
            Trade::Offer(issuer) => Finance::Offer(issuer, amount, self.stake / 100.0),
            Trade::BuyOfz(months) => Finance::BuyOfz(amount, months),
            Trade::SellAll(stock) => {
                let price = game.world.exchange.listings.get(&stock)?.price;
                let count = game.company().portfolio.available(stock);
                let price = ((price * 97.0).floor() / 100.0).max(0.01);
                Finance::Order(stock, Side::Sell, count, price)
            }
            Trade::Cancel(id) => Finance::Cancel(id),
            Trade::SellOfz(id) => Finance::SellOfz(id),
            Trade::CancelOffer(id) => Finance::CancelOffer(id),
            Trade::RepayMargin => Finance::RepayMargin(amount),
            Trade::Ipo => Finance::Ipo(self.ipo_count, self.ipo_price.unwrap_or(value(game))),
            Trade::Dividend(share) => Finance::Dividend(share),
            Trade::Respond(id, yes) => Finance::Respond(id, yes),
            Trade::Issue(months) => Finance::Issue(amount, self.coupon / 100.0, months),
            Trade::UpgradeStage => Finance::UpgradeStage,
        })
    }
}

pub(super) fn titled(sticker: Sticker, line: Line) -> Line {
    Line::Sticker(sticker, Box::new(line))
}

fn cents(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// Оценка одной акции компании игрока, вниз до цента.
fn value(game: &Game) -> f64 {
    let worth = game.world.net_worth(game.player);
    (worth / f64::from(SHARES) * 100.0).floor() / 100.0
}

pub(super) fn percent(x: f64) -> String {
    format!("{:.1}%", x * 100.0)
}

/// Число с пробелами: `10 000`.
fn count(n: u32) -> String {
    money(f64::from(n)).trim_start_matches('$').into()
}

pub fn stock_name(game: &Game, stock: Stock) -> String {
    match stock {
        Stock::Npc(npc) => npc.def().name.into(),
        Stock::Public(id) => game.world.companies[id.index()].name.clone(),
    }
}

fn last_price(game: &Game, stock: Stock) -> f64 {
    let listing = game.world.exchange.listings.get(&stock);
    listing.map_or(0.0, |l| l.price)
}

pub(super) fn item(label: impl Into<String>, deed: Deed, tone: Tone) -> Item {
    (label.into(), Action::Exchange(deed), tone)
}

fn deal(label: impl Into<String>, trade: Trade, tone: Tone) -> Item {
    item(label, Deed::Trade(trade), tone)
}

pub(super) fn field(label: &str, field: Field, value: String, presets: &[(&str, f64)]) -> Line {
    let presets = presets
        .iter()
        .map(|&(name, v)| item(name, Deed::Set(field, v), Tone::Plain));
    Line::Field {
        label: label.into(),
        field,
        value,
        presets: presets.collect(),
    }
}

fn amount(state: &State) -> Line {
    let presets = [("$10 тыс.", 1e4), ("$100 тыс.", 1e5), ("$1 млн", 1e6)];
    field("Сумма:", Field::Amount, money(state.amount), &presets)
}

pub fn contents(country: &Country, game: &Game, state: &State) -> Contents {
    let tab = |tab, name: &str| item(name, Deed::Tab(tab), Tone::chosen(state.tab == tab));
    let mut tabs = vec![
        tab(Tab::Banks, "Банки"),
        tab(Tab::Accounts, "Мои счета"),
        tab(Tab::Market, "Биржа"),
        tab(Tab::Portfolio, "Портфель"),
        tab(Tab::Company, "Компания"),
    ];
    if state.tab == Tab::Own || !accounts::own_banks(game).is_empty() {
        tabs.insert(2, tab(Tab::Own, "Мой банк"));
    }
    let (mut left, right) = match state.tab {
        Tab::Banks => bank::contents(country, game, &state.bank),
        Tab::Accounts => accounts::contents(country, game, &state.bank),
        Tab::Own => accounts::own(country, game, &state.bank),
        Tab::Market => (market(game, state), paper(game, state)),
        Tab::Portfolio => portfolio(game, state),
        Tab::Company => company(game, state),
    };
    left.insert(0, Line::Row(tabs));
    Contents { left, right }
}

/// Название, цена, изменение за месяц, оценка.
const WIDTHS: [f32; 4] = [292., 78., 74., 78.];

fn market(game: &Game, state: &State) -> Vec<Line> {
    let listings = &game.world.exchange.listings;
    let mut stocks: Vec<Stock> = listings.keys().copied().collect();
    // компании игроков сверху
    stocks.sort_by_key(|&s| (matches!(s, Stock::Npc(_)), stock_name(game, s)));
    let mut out = vec![Line::Note(
        "Бумага · цена последней сделки · изменение за месяц · оценка капитала".into(),
    )];
    for stock in stocks {
        let l = &listings[&stock];
        let tag = match stock {
            Stock::Npc(_) => "",
            Stock::Public(id) if id == game.player => " (ваша)",
            Stock::Public(_) if !l.ipo => " (без IPO)",
            Stock::Public(_) => "",
        };
        let cells = vec![
            stock_name(game, stock) + tag,
            px(l.price),
            // «+ 0.0» убирает минус у нуля
            format!(
                "{:+.1}%",
                (change(&l.history, l.price) * 1000.0).round() / 10.0 + 0.0
            ),
            px(l.value),
        ];
        out.push(Line::Record(
            Sticker::stock(stock),
            cells,
            &WIDTHS,
            Action::Exchange(Deed::Select(stock)),
            Tone::chosen(state.stock == Some(stock)),
        ));
    }
    let key = game.company().credit.key;
    out.push(titled(
        Sticker::Bond,
        Line::Heading("ОФЗ — облигации государства".into()),
    ));
    out.push(Line::Note(
        "Купон раз в месяц, в конце срока — номинал. Продать досрочно — 99% номинала.".into(),
    ));
    out.push(amount(state));
    let ofz = BOND_TERMS.map(|months| {
        let label = format!("Купить: {months} мес. · {}", percent(ofz_rate(key, months)));
        deal(label, Trade::BuyOfz(months), Tone::Template)
    });
    out.push(Line::Row(ofz.into()));
    out
}

/// Изменение цены от прошлой месячной отметки (`Exchange.view`).
pub fn change(history: &[f64], price: f64) -> f64 {
    match history {
        [.., before, _] if *before > 0.0 => price / before - 1.0,
        _ => 0.0,
    }
}

/// Уровни книги: одинаковые цены складываются, лучшие первыми.
fn book(game: &Game, stock: Stock, side: Side) -> String {
    let mut levels: Vec<(f64, u32)> = Vec::new();
    for (_, order) in game.world.order_book(stock, side) {
        match levels.last_mut().filter(|(price, _)| *price == order.price) {
            Some((_, n)) => *n += order.count,
            None => levels.push((order.price, order.count)),
        }
    }
    let levels = levels.iter().take(5);
    let text: Vec<_> = levels
        .map(|&(price, n)| format!("{} × {}", count(n), px(price)))
        .collect();
    if text.is_empty() {
        "—".into()
    } else {
        text.join(", ")
    }
}

/// Выбранная бумага: цена, график, книга и сделки.
fn paper(game: &Game, state: &State) -> Vec<Line> {
    let found = state
        .stock
        .and_then(|s| Some((s, game.world.exchange.listings.get(&s)?)));
    let Some((stock, l)) = found else {
        return vec![
            titled(Sticker::Chart, Line::Title("Бумага".into())),
            Line::Note("Выберите компанию в списке слева.".into()),
            Line::Note("Цена — последняя сделка; без сделок она тянется к оценке капитала. NPC-корпорации торгуются всегда: биржа продаёт их на 1% дороже оценки и покупает на 1% дешевле.".into()),
        ];
    };
    let issuer = match stock {
        Stock::Public(id) => Some(id),
        Stock::Npc(_) => None,
    };
    let own = issuer == Some(game.player);
    let sigma = volatility(&l.history);
    let mut out = vec![titled(
        Sticker::stock(stock),
        Line::Title(stock_name(game, stock)),
    )];
    let candles = quotes::candles(l, game.world.cities.day, state.zoom);
    if candles.len() < 2 {
        out.push(Line::Note(
            "График появится через пару игровых дней торгов.".into(),
        ));
    } else {
        out.push(Line::Quotes(Quotes {
            candles,
            look: state.look,
        }));
    }
    let mut views: Vec<Item> = Look::ALL
        .iter()
        .map(|&(look, name)| item(name, Deed::Look(look), Tone::chosen(state.look == look)))
        .collect();
    let (span, step) = ZOOMS[state.zoom];
    views.push(item("−", Deed::Zoom(false), Tone::Template));
    views.push(item("+", Deed::Zoom(true), Tone::Template));
    out.push(Line::Row(views));
    out.push(Line::Note(match step {
        1 => format!("Видно {span} дней, столбец — день. «−» отдаляет, «+» приближает."),
        _ => format!("Видно {span} дней, столбец — {step} дн. «−» отдаляет, «+» приближает."),
    }));
    out.push(Line::Text(format!(
        "Цена {} · оценка {} · волатильность {} · капитализация {}",
        px(l.price),
        px(l.value),
        percent(sigma),
        money(l.price * f64::from(SHARES))
    )));
    if let Some(id) = issuer {
        let share = game.world.companies[id.index()].portfolio.dividend;
        if share > 0.0 {
            out.push(Line::Note(format!(
                "Дивиденды {:.0}% прибыли",
                share * 100.0
            )));
        }
    }
    out.push(Line::Good(format!(
        "Покупают: {}",
        book(game, stock, Side::Buy)
    )));
    out.push(Line::Bad(format!(
        "Продают: {}",
        book(game, stock, Side::Sell)
    )));
    if issuer.is_none() {
        out.push(Line::Note(format!(
            "Биржа: продаёт по {}, покупает по {}",
            px(l.value * (1.0 + SPREAD)),
            px(l.value * (1.0 - SPREAD))
        )));
    }
    let held = game.company().portfolio.available(stock);
    out.push(field(
        "Акций:",
        Field::Shares,
        count(state.count),
        &[("100", 100.0), ("1 000", 1e3), ("10 000", 1e4)],
    ));
    let price = state.price.unwrap_or(cents(l.price));
    let mut prices = field(
        "Цена, $:",
        Field::Price,
        format!("{price:.2}"),
        &[
            ("−5%", cents(l.price * 0.95)),
            ("+5%", cents(l.price * 1.05)),
        ],
    );
    if let Line::Field { presets, .. } = &mut prices {
        let tone = Tone::chosen(state.price.is_none());
        presets.insert(1, item("рынок", Deed::MarketPrice, tone));
    }
    out.push(prices);
    let n = count(state.count);
    out.push(Line::Row(vec![
        deal(
            format!("Купить {n} · {}", money(f64::from(state.count) * price)),
            Trade::Buy,
            Tone::Go,
        ),
        deal(format!("Продать {n}"), Trade::Sell, Tone::Danger),
        deal("С плечом ×2", Trade::Margin, Tone::Plain),
    ]));
    out.push(Line::Note(format!("У вас свободно {} акций. Заявка, которая не исполнилась сразу, ждёт в книге. С плечом — только то, что исполнится сразу; собственных средств меньше 30% — маржин-колл.", count(held))));
    if own {
        out.push(Line::Text("Это ваша компания: покупка — выкуп своих акций с рынка; продажа — не больше 49% всего.".into()));
    }

    out.push(titled(
        Sticker::Coin,
        Line::Heading("Опционы (биржа — маркетмейкер)".into()),
    ));
    let strikes = ["Страйк −10%", "По рынку", "Страйк +10%"];
    let strikes = strikes.iter().enumerate();
    out.push(Line::Row(
        strikes
            .map(|(i, &t)| item(t, Deed::Strike(i), Tone::chosen(state.strike == i)))
            .collect(),
    ));
    let strike = cents(l.price * OPTION_STRIKES[state.strike]);
    for days in OPTION_DAYS {
        let offers = [(OptionKind::Call, "Колл"), (OptionKind::Put, "Пут")];
        let offers = offers.map(|(kind, title)| {
            let one = kind.premium(l.price, strike, f64::from(days) / 360.0, sigma);
            let label = format!(
                "{title} {days} дн. · {}",
                money(one * f64::from(state.count))
            );
            deal(label, Trade::Option(kind, days), Tone::Template)
        });
        out.push(Line::Row(offers.into()));
    }
    out.push(Line::Note(format!("На {n} акций, страйк {}. Колл платит рост выше страйка, пут — падение ниже; расчёт деньгами в день исполнения.", px(strike))));

    let Some(id) = issuer else { return out };
    if let Some(bond) = game.world.companies[id.index()].portfolio.issue {
        out.push(titled(
            Sticker::Bond,
            Line::Heading("Облигации компании".into()),
        ));
        out.push(Line::Text(format!(
            "Купон {} годовых, срок {} мес. (осталось {}), продано {} из {}. Не заплатит — дефолт.",
            percent(bond.coupon),
            bond.months,
            bond.left,
            money(game.world.bonds_sold(id)),
            money(bond.amount)
        )));
        if !own {
            out.push(amount(state));
            let label = format!("Купить облигации на {}", money(state.amount));
            out.push(Line::Row(vec![deal(
                label,
                Trade::BuyBond(id),
                Tone::Template,
            )]));
        }
    }
    if !own {
        out.push(titled(
            Sticker::Money,
            Line::Heading("Вложиться в компанию".into()),
        ));
        out.push(Line::Note(
            "Владелец решит сам. Деньги резервируются до ответа; отказ — вернутся.".into(),
        ));
        out.push(amount(state));
        out.push(field(
            "Доля, %:",
            Field::Stake,
            format!("{}", state.stake),
            &[("1%", 1.0), ("5%", 5.0), ("10%", 10.0), ("25%", 25.0)],
        ));
        let label = format!("Предложить {} за {}%", money(state.amount), state.stake);
        out.push(Line::Row(vec![deal(label, Trade::Offer(id), Tone::Go)]));
    }
    out
}

fn portfolio(game: &Game, state: &State) -> (Vec<Line>, Vec<Line>) {
    let p = &game.company().portfolio;
    let me = Stock::Public(game.player);
    let worth = game.world.holdings(game.player);
    let mut left = vec![titled(Sticker::Briefcase, Line::Heading("Акции".into()))];
    let mut total = format!(
        "Стоимость акций {} · маржинальный долг {}",
        money(worth),
        money(p.margin)
    );
    let equity = (worth - p.margin) / worth;
    let in_debt = p.margin > 0.0 && worth > 0.0;
    if in_debt {
        total += &format!(" · собственные средства {}", percent(equity));
    }
    left.push(if in_debt && equity < 0.4 {
        Line::Bad(total)
    } else {
        Line::Good(total)
    });
    let shares = p.shares.iter().filter(|(s, _)| **s != me);
    for (&stock, &n) in shares {
        let price = last_price(game, stock);
        let text = format!(
            "{}\n{} акций · {} · {}",
            stock_name(game, stock),
            count(n),
            px(price),
            money(price * f64::from(n))
        );
        let mut buttons = vec![item("Открыть", Deed::Select(stock), Tone::Plain)];
        if p.available(stock) > 0 {
            buttons.push(deal(
                "Продать по рынку",
                Trade::SellAll(stock),
                Tone::Danger,
            ));
        }
        left.push(Line::Entry(text, buttons));
    }
    if !p.shares.keys().any(|&s| s != me) {
        left.push(Line::Note(
            "Акций нет. Купите их на вкладке «Биржа».".into(),
        ));
    }
    if p.margin > 0.0 {
        left.push(amount(state));
        let label = format!("Погасить долг на {}", money(state.amount));
        left.push(Line::Row(vec![deal(label, Trade::RepayMargin, Tone::Go)]));
        left.push(Line::Note(format!("Долг растёт под ключевую ставку + {:.0}%. Собственных средств меньше 30% — биржа продаст акции на 5% дешевле рынка.", MARGIN_SPREAD * 100.0)));
    }
    left.push(titled(
        Sticker::Chart,
        Line::Heading("Заявки в книгах".into()),
    ));
    for o in &p.orders {
        let verb = match o.side {
            Side::Buy => "Покупка",
            Side::Sell => "Продажа",
        };
        left.push(Line::Entry(
            format!(
                "{verb} {} акций: {}, по {}",
                count(o.count),
                stock_name(game, o.stock),
                px(o.price)
            ),
            vec![deal("Снять", Trade::Cancel(o.id), Tone::Plain)],
        ));
    }
    if p.orders.is_empty() {
        left.push(Line::Note("Заявок нет.".into()));
    }

    let mut right = vec![titled(Sticker::Coin, Line::Heading("Опционы".into()))];
    for o in &p.options {
        let now = o.kind.payoff(last_price(game, o.stock), o.strike) * f64::from(o.count);
        let kind = match o.kind {
            OptionKind::Call => "Колл",
            OptionKind::Put => "Пут",
        };
        let text = format!(
            "{kind} · {} · {} акций · страйк {} · до {} · премия {} · сейчас стоит {}",
            stock_name(game, o.stock),
            count(o.count),
            px(o.strike),
            date(o.expires),
            money(o.premium),
            money(now)
        );
        right.push(if now > o.premium {
            Line::Good(text)
        } else {
            Line::Text(text)
        });
    }
    if p.options.is_empty() {
        right.push(Line::Note("Опционов нет.".into()));
    }
    right.push(titled(Sticker::Bond, Line::Heading("Облигации".into())));
    for b in &p.ofz {
        right.push(Line::Entry(
            format!(
                "ОФЗ · {} · купон {} · осталось {} мес.",
                money(b.amount),
                percent(b.coupon),
                b.left
            ),
            vec![deal("Продать (99%)", Trade::SellOfz(b.id), Tone::Danger)],
        ));
    }
    for (&id, &sum) in &p.bonds {
        let issuer = &game.world.companies[id.index()];
        let coupon = issuer.portfolio.issue.map_or(0.0, |b| b.coupon);
        right.push(Line::Text(format!(
            "{} · {} · купон {}",
            issuer.name,
            money(sum),
            percent(coupon)
        )));
    }
    if p.ofz.is_empty() && p.bonds.is_empty() {
        right.push(Line::Note("Облигаций нет.".into()));
    }
    if !p.offers.is_empty() {
        right.push(titled(
            Sticker::Money,
            Line::Heading("Ваши заявки на вложение".into()),
        ));
    }
    for o in &p.offers {
        right.push(Line::Entry(
            format!(
                "{} за {} · {} — ждёт ответа владельца",
                money(o.amount),
                percent(f64::from(o.count) / f64::from(SHARES)),
                stock_name(game, Stock::Public(o.issuer))
            ),
            vec![deal("Отозвать", Trade::CancelOffer(o.id), Tone::Plain)],
        ));
    }
    (left, right)
}

/// Стадия компании, а для АО — свои акции, дивиденды, вложения и облигации.
fn company(game: &Game, state: &State) -> (Vec<Line>, Vec<Line>) {
    let c = game.company();
    let world = &game.world;
    let worth = world.net_worth(game.player);
    let def = c.stage.def();
    let mut left = vec![
        titled(
            Sticker::Office,
            Line::Heading(format!("{} · {}", c.name, def.name)),
        ),
        Line::Good(format!("Капитал: {}", money(worth))),
    ];
    if !def.perks.is_empty() {
        left.push(Line::Text(format!("Сейчас: {}", def.perks)));
    }
    if let Some(next) = c.stage.next() {
        let next = next.def();
        left.push(Line::Note(format!(
            "Следующая стадия — {}: нужен капитал {}. Даёт: {}.",
            next.name,
            money(next.need),
            next.perks
        )));
        let tone = if worth >= next.need {
            Tone::Go
        } else {
            Tone::Plain
        };
        let label = format!("Стать {}", next.name);
        left.push(Line::Row(vec![deal(label, Trade::UpgradeStage, tone)]));
    }
    if c.stage != CompanyStage::Public {
        let note = "Свои акции, дивиденды и облигации появляются у АО.";
        return (
            left,
            vec![
                titled(Sticker::Chart, Line::Heading("Акции компании".into())),
                Line::Note(note.into()),
            ],
        );
    }
    let me = Stock::Public(game.player);
    let own = c.portfolio.held(me);
    let part = |n: u32| percent(f64::from(n) / f64::from(SHARES));
    left.push(titled(Sticker::Chart, Line::Heading("Акции АО".into())));
    left.push(Line::Text(format!(
        "У вас {} акций из {} ({}) · оценка {} за акцию · цена на бирже {}",
        count(own),
        count(SHARES),
        part(own),
        px(value(game)),
        px(last_price(game, me))
    )));
    let free = c.portfolio.available(me).saturating_sub(CONTROL);
    if free > 0 {
        left.push(Line::Note(format!("IPO и допродажа: выставить можно ещё {} акций — контроль (51%) остаётся у вас. Цена — от половины оценки до оценки.", count(free))));
        let presets = [
            ("10%", f64::from(free.min(100_000))),
            ("25%", f64::from(free.min(250_000))),
            ("Всё", f64::from(free)),
        ];
        left.push(field(
            "Акций:",
            Field::IpoCount,
            count(state.ipo_count),
            &presets,
        ));
        let v = value(game);
        let price = state.ipo_price.unwrap_or(v);
        left.push(field(
            "Цена, $:",
            Field::IpoPrice,
            format!("{price:.2}"),
            &[
                ("50%", cents(v * 0.5)),
                ("75%", cents(v * 0.75)),
                ("оценка", v),
            ],
        ));
        let label = format!("Выставить {} по {}", count(state.ipo_count), px(price));
        left.push(Line::Row(vec![deal(label, Trade::Ipo, Tone::Go)]));
    } else {
        left.push(Line::Note(
            "Выставлено максимально (49%). Выкупить свои акции — на вкладке «Биржа».".into(),
        ));
    }
    left.push(titled(
        Sticker::Briefcase,
        Line::Heading("Акционеры".into()),
    ));
    let market = world.exchange.listings.get(&me).map_or(0, |l| l.inventory);
    let holders: Vec<_> = world
        .companies
        .iter()
        .enumerate()
        .filter(|&(i, _)| i != game.player.index())
        .map(|(_, c)| (c.name.as_str(), c.portfolio.held(me)))
        .chain(std::iter::once(("Биржа (маркетмейкер)", market)))
        .filter(|&(_, n)| n > 0)
        .collect();
    if holders.is_empty() {
        left.push(Line::Note("Кроме вас — никого.".into()));
    }
    for (name, n) in holders {
        left.push(Line::Text(format!(
            "{name} — {} акций ({})",
            count(n),
            part(n)
        )));
    }

    let mut right = vec![
        Line::Heading(format!(
            "Дивиденды: {:.0}% месячной прибыли",
            c.portfolio.dividend * 100.0
        )),
        Line::Note(
            "Раз в месяц доля прибыли уходит держателям акций по их доле; ваша часть остаётся у вас."
                .into(),
        ),
        Line::Row(
            [0.0, 0.1, 0.25, 0.5]
                .map(|share| {
                    let chosen = (c.portfolio.dividend - share).abs() < 0.001;
                    let label = format!("{:.0}%", share * 100.0);
                    deal(label, Trade::Dividend(share), Tone::chosen(chosen))
                })
                .into(),
        ),
        titled(Sticker::Money, Line::Heading("Входящие заявки на вложение".into())),
    ];
    let before = right.len();
    for (investor, o) in world.incoming_offers(game.player) {
        right.push(Line::Text(format!(
            "{} хочет вложить {} за {}",
            world.companies[investor.index()].name,
            money(o.amount),
            part(o.count)
        )));
        right.push(Line::Row(vec![
            deal("Подтвердить", Trade::Respond(o.id, true), Tone::Go),
            deal("Отказать", Trade::Respond(o.id, false), Tone::Danger),
        ]));
    }
    if right.len() == before {
        right.push(Line::Note("Заявок нет.".into()));
    }
    right.push(titled(
        Sticker::Bond,
        Line::Heading("Облигации компании".into()),
    ));
    if let Some(b) = c.portfolio.issue {
        right.push(Line::Text(format!("Выпуск {}, купон {}, осталось {} мес. Купон платится каждый месяц, в конце — номинал. Не хватит денег — дефолт и рейтинг −{DEFAULT_PENALTY}.", money(b.amount), percent(b.coupon), b.left)));
    } else {
        right.push(Line::Note(
            "Выпуск — заём у других компаний: деньги приходят по мере покупки.".into(),
        ));
        right.push(amount(state));
        right.push(field(
            "Купон, %:",
            Field::Coupon,
            format!("{}", state.coupon),
            &[("8%", 8.0), ("12%", 12.0), ("16%", 16.0)],
        ));
        let terms = BOND_TERMS.map(|months| {
            let label = format!("Выпустить на {months} мес.");
            deal(label, Trade::Issue(months), Tone::Template)
        });
        right.push(Line::Row(terms.into()));
    }
    (left, right)
}

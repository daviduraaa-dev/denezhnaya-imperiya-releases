//! Разделы «Мои счета» и «Мой банк» окна «Банк»: вклады, кредиты и ипотека в выбранном банке,
//! договоры с графиком и просрочкой, рейтинг; для владельца частного банка — ставки, хранилище и
//! доля для других компаний. Что можно, а что нет, решает `core`.

use di_core::{
    BuildingId, Country, Game, UnitKind,
    command::Finance,
    company::OwnedBuilding,
    finance::{
        BankReport, COLLECT_MISSED, COLLECT_OVERDRAFT_DAYS, DEPOSIT_TERMS, LOAN_TERMS, Loan,
        MAX_DEPOSITS, MAX_LOANS, MAX_RATE, MIN_AMOUNT, MISSED_FEE, MONTH, MORTGAGE_TERMS, RESERVE,
        Terms, annuity, building_value,
    },
};
use di_lang::{Phrase, num, tr};

use super::bank::{State, amount_field, interest};
use super::exchange::{Deed as Window, Tab, field, item, percent, percent0, titled};
use super::{Item, Line};
use crate::lines::{Field, Tone};
use crate::lines::{date, money};
use crate::stickers::Sticker;
use crate::widgets::LIGHT;

/// Договор, условия которого игрок проверяет перед подписью: срок, месяцев.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Draft {
    Deposit(u32),
    Loan(u32),
    Mortgage(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Deed {
    Draft(Draft),
    /// Здание в залог.
    Pledge(BuildingId),
    /// Показать график кредита или спрятать.
    Schedule(u32),
    /// Какой из своих банков показан.
    Own(BuildingId),
    /// Сделка: ровно то, что написано на кнопке.
    Deal(Finance),
}

impl State {
    /// Действие раздела; сделка возвращается командой экономике.
    pub fn deal(&mut self, deed: Deed) -> Option<Finance> {
        match deed {
            Deed::Draft(draft) => {
                self.draft = (self.draft != Some(draft)).then_some(draft);
            }
            Deed::Pledge(id) => self.pledge = Some(id),
            Deed::Schedule(id) => {
                self.schedule = (self.schedule != Some(id)).then_some(id);
            }
            Deed::Own(id) => self.own = Some(id),
            Deed::Deal(deal) => {
                let contract = matches!(
                    deal,
                    Finance::Deposit(..) | Finance::Borrow(..) | Finance::Mortgage(..)
                );
                // второй щелчок подряд не берёт второй такой же кредит
                if contract && self.draft.take().is_none() {
                    return None;
                }
                if matches!(deal, Finance::Rate(..)) {
                    self.rate = None;
                }
                return Some(deal);
            }
        }
        None
    }

    /// Здание в залог: выбранное, если оно ещё свободно, иначе самое дорогое.
    fn pledged(&self, game: &Game) -> Option<BuildingId> {
        let free = pledges(game);
        let chosen = free.iter().find(|b| Some(b.id) == self.pledge);
        chosen.or(free.first()).map(|b| b.id)
    }
}

/// Здания без залога, дорогие первыми.
fn pledges(game: &Game) -> Vec<&OwnedBuilding> {
    let company = game.company();
    let free = company.buildings.iter();
    let free = free.filter(|b| company.credit.collateral(b.id).is_none());
    let mut free: Vec<_> = free.map(|b| (building_value(b), b)).collect();
    free.sort_by(|a, b| b.0.total_cmp(&a.0));
    free.into_iter().map(|(_, b)| b).collect()
}

/// Столько зданий предлагается в залог: остальные дешевле.
const PLEDGES: usize = 8;
/// Столько ближайших платежей видно в графике.
const PAYMENTS: u32 = 12;
/// Столько последних записей видно в истории.
const LOG: usize = 8;

fn deed(label: impl Into<String>, deed: Deed, tone: Tone) -> Item {
    item(label, Window::Account(deed), tone)
}

fn deal(label: impl Into<String>, deal: Finance, tone: Tone) -> Item {
    deed(label, Deed::Deal(deal), tone)
}

pub fn contents(country: &Country, game: &Game, state: &State) -> (Vec<Line>, Vec<Line>) {
    (offers(country, game, state), contracts(game, state))
}

fn place(country: &Country, b: &OwnedBuilding) -> String {
    let city = country.city_of(b.plot);
    let city = city.map_or(String::new(), |c| country.city(c).name.to_string());
    format!("{} · {city}", super::numbered(b.kind, b.id))
}

/// Левый столбец: что можно оформить в выбранном банке.
fn offers(country: &Country, game: &Game, state: &State) -> Vec<Line> {
    let bank = state.chosen(country, game);
    let credit = &game.company().credit;
    let sum = state.amount;
    let mut out = vec![
        Line::Entry(
            tr!(
                "→ Вы работаете с: {bank}\n{loan}",
                bank = &bank.name,
                loan = match bank.loan {
                    Some(_) if bank.no_loan.is_none() =>
                        tr!("Кредит бизнесу — до {sum}", sum = money(bank.limit)),
                    _ => bank.about.to_string(),
                }
            ),
            vec![item(
                tr!("Другой банк"),
                Window::Tab(Tab::Banks),
                Tone::Plain,
            )],
        ),
        amount_field(state),
    ];
    let draft = |draft, label: String| {
        let tone = Tone::chosen(state.draft == Some(draft));
        deed(label, Deed::Draft(draft), tone)
    };

    out.push(titled(Sticker::Coin, Line::Heading(tr!("Открыть вклад"))));
    let terms = DEPOSIT_TERMS.into_iter().zip(bank.deposits);
    let terms: Vec<_> = terms
        .filter_map(|(months, rate)| {
            let term = if months == 0 {
                tr!("Без срока")
            } else {
                tr!("{months} мес.", months)
            };
            let label = format!("{term} · {}", percent(rate?));
            Some(draft(Draft::Deposit(months), label))
        })
        .collect();
    out.push(if terms.is_empty() {
        Line::Note(tr!("Этот банк вкладов не принимает."))
    } else {
        Line::Row(terms)
    });

    out.push(titled(Sticker::Money, Line::Heading(tr!("Взять кредит"))));
    let months = |list: &[u32], rate: f64, kind: fn(u32) -> Draft| {
        let terms = list.iter().map(|&months| {
            let pay = money(annuity(sum, rate, months));
            draft(
                kind(months),
                tr!("{months} мес. · {payment}/мес.", months, payment = pay),
            )
        });
        Line::Row(terms.collect())
    };
    out.push(match bank.loan {
        Some(rate) => months(&LOAN_TERMS, rate, Draft::Loan),
        None => Line::Note(tr!("Этот банк кредитов бизнесу не выдаёт.")),
    });

    out.push(titled(
        Sticker::Office,
        Line::Heading(tr!("Ипотека под здание")),
    ));
    match bank.mortgage {
        None => out.push(Line::Note(tr!(
            "Этот банк ипотеки не выдаёт. Она есть в государственном банке и в «Ипотечном доме»."
        ))),
        Some(rate) => {
            out.push(months(&MORTGAGE_TERMS, rate, Draft::Mortgage));
            let free = pledges(game);
            let pledged = state.pledged(game);
            for b in free.iter().take(PLEDGES) {
                let most = (building_value(b) * bank.mortgage_share).floor();
                let label = tr!(
                    "{place} · даст до {sum}",
                    place = place(country, b),
                    sum = money(most)
                );
                let tone = Tone::chosen(pledged == Some(b.id));
                out.push(Line::Row(vec![deed(label, Deed::Pledge(b.id), tone)]));
            }
            out.push(Line::Note(match free.len() {
                0 => tr!("Свободных зданий нет: заложить нечего."),
                n if n > PLEDGES => tr!("Показаны {shown} самых дорогих из {total}. Заложенное здание нельзя снести и продать.", shown = PLEDGES, total = n),
                _ => tr!("Заложенное здание нельзя снести и продать до погашения."),
            }));
        }
    }
    if let Some(draft) = state.draft {
        // договор — сразу под суммой, чтобы его не искать внизу
        let check = check(country, game, state, &bank, draft);
        out.splice(2..2, check);
    }
    if credit.deposits.len() >= MAX_DEPOSITS || credit.loans.len() >= MAX_LOANS {
        out.push(Line::Note(tr!(
            "Всего можно держать {deposits} вкладов и {loans} кредитов.",
            deposits = MAX_DEPOSITS,
            loans = MAX_LOANS
        )));
    }
    out
}

/// Условия договора до подписи: сколько платить, сколько переплата, почему могут отказать.
fn check(country: &Country, game: &Game, state: &State, bank: &Terms, draft: Draft) -> Vec<Line> {
    let company = game.company();
    let sum = state.amount;
    let mut out = vec![titled(
        Sticker::Briefcase,
        Line::Heading(tr!("Договор: {bank}", bank = &bank.name)),
    )];
    let mut refusal = (sum < MIN_AMOUNT).then(|| tr!("Сумма — от {sum}", sum = money(MIN_AMOUNT)));
    let sign = match draft {
        Draft::Deposit(months) => {
            let i = DEPOSIT_TERMS.iter().position(|&m| m == months);
            let Some(rate) = i.and_then(|i| bank.deposits[i]) else {
                return Vec::new();
            };
            refusal = refusal.or(bank.no_deposit.as_ref().map(Phrase::to_string));
            if company.cash < sum {
                refusal = refusal.or(Some(tr!("Не хватает денег на счёте")));
            }
            out.push(Line::Text(if months == 0 {
                tr!("{sum} под {rate} в год. За месяц накапает {interest}, снять можно в любой день.", sum = money(sum), rate = percent(rate), interest = money(interest(sum, rate, 1)))
            } else {
                tr!("{sum} под {rate} в год на {months} мес. {day} вернётся {total}. Раньше срока — без процентов.", sum = money(sum), rate = percent(rate), months, day = date(company.day + months * MONTH), total = money(sum + interest(sum, rate, months)))
            }));
            Some((
                tr!("Положить {sum}", sum = money(sum)),
                Finance::Deposit(bank.bank, sum, months),
            ))
        }
        Draft::Loan(months) | Draft::Mortgage(months) => {
            let mortgage = matches!(draft, Draft::Mortgage(_));
            let rate = if mortgage { bank.mortgage } else { bank.loan };
            let Some(rate) = rate else {
                return Vec::new();
            };
            refusal = refusal.or(bank.no_loan.as_ref().map(Phrase::to_string));
            let pledged = state.pledged(game).filter(|_| mortgage);
            let most = if mortgage {
                let pledged = pledged.and_then(|id| company.building(id));
                if let Some(b) = pledged {
                    out.push(Line::Text(tr!(
                        "В залог: {place}",
                        place = place(country, b)
                    )));
                }
                pledged.map_or(0.0, |b| (building_value(b) * bank.mortgage_share).floor())
            } else {
                bank.limit
            };
            if sum > most {
                refusal = refusal.or(Some(tr!("Банк даст не больше {sum}", sum = money(most))));
            }
            let pay = annuity(sum, rate, months);
            let total = pay * f64::from(months);
            out.push(Line::Text(tr!(
                "{sum} под {rate} в год на {months} мес.",
                sum = money(sum),
                rate = percent(rate),
                months
            )));
            out.push(Line::Tiles(vec![
                (money(pay), tr!("платёж в месяц"), bevy::color::Color::WHITE),
                (money(total - sum), tr!("переплата"), crate::lines::PINK),
                (money(total), tr!("вернёте всего"), LIGHT),
            ]));
            out.push(Line::Note(tr!("Первый платёж — {day}. Пропуск: рейтинг −8 и пеня {fee}% платежа; {limit} месяца просрочки — банк продаст здание за полцены.", day = date(company.day + MONTH), fee = num(MISSED_FEE * 100.0, 0), limit = COLLECT_MISSED)));
            let contract = if mortgage {
                pledged.map(|id| Finance::Mortgage(bank.bank, sum, months, id))
            } else {
                Some(Finance::Borrow(bank.bank, sum, months))
            };
            contract.map(|c| (tr!("Взять {sum}", sum = money(sum)), c))
        }
    };
    if let Some(why) = refusal {
        out.push(Line::Bad(tr!("Не оформят. {reason}.", reason = why)));
    } else if let Some((label, contract)) = sign {
        out.push(Line::Row(vec![deal(label, contract, Tone::Go)]));
    }
    out
}

/// Правый столбец: действующие договоры, рейтинг и история.
fn contracts(game: &Game, state: &State) -> Vec<Line> {
    let company = game.company();
    let credit = &company.credit;
    let mut out = vec![titled(Sticker::Coin, Line::Heading(tr!("Ваши вклады")))];
    let bank_name = |bank: &Option<di_core::finance::Partner>| {
        bank.as_ref().map_or(tr!("Государственный банк"), |b| {
            b.name.clone().to_string()
        })
    };
    for d in &credit.deposits {
        let early = d.ends.is_some_and(|ends| company.day < ends);
        let term = d.ends.map_or(tr!("без срока"), |ends| {
            tr!("до {day}", day = date(ends))
        });
        let label = if early {
            tr!("Снять досрочно")
        } else {
            tr!("Снять##деньги со вклада")
        };
        let earned = d.amount - d.paid_in;
        let earned = if early {
            tr!(
                "проценты {earned} — пропадут, если снять раньше",
                earned = money(earned)
            )
        } else {
            tr!("проценты {earned}", earned = money(earned))
        };
        out.push(Line::Entry(
            format!(
                "{} · {} · {} · {term}\n{earned}",
                bank_name(&d.bank),
                money(d.amount),
                percent(d.rate)
            ),
            vec![deal(label, Finance::Withdraw(d.id), Tone::Plain)],
        ));
    }
    if credit.deposits.is_empty() {
        out.push(Line::Note(tr!("Вкладов нет.")));
    }

    out.push(titled(Sticker::Money, Line::Heading(tr!("Ваши кредиты"))));
    for l in &credit.loans {
        loan(&mut out, company.cash, state, l, &bank_name(&l.bank));
    }
    if credit.loans.is_empty() {
        out.push(Line::Note(tr!("Кредитов нет.")));
    }
    if company.cash < 0.0 {
        out.push(Line::Bad(tr!("На счёте {cash}: госбанк покрывает минус под {rate} в год. Дней в минусе: {days} из {limit}, потом он продаст самое дорогое здание за полцены.", cash = money(company.cash), rate = percent(credit.overdraft_rate()), days = credit.overdraft_days, limit = COLLECT_OVERDRAFT_DAYS)));
    } else {
        out.push(Line::Note(tr!(
            "Если деньги уйдут в минус, госбанк покроет его под {rate} в год.",
            rate = percent(credit.overdraft_rate())
        )));
    }

    let rating = tr!(
        "Кредитный рейтинг: {rating} из 100",
        rating = num(credit.rating.floor(), 0)
    );
    out.push(titled(Sticker::Chart, Line::Heading(rating)));
    let debt = company.debt();
    let assets = game.world.net_worth(game.player) + debt;
    if debt > 0.0 {
        let share = debt / assets.max(1.0) * 100.0;
        let text = tr!(
            "Долги — {share}% всего, что у вас есть",
            share = num(share, 0)
        );
        out.push(if share > 90.0 {
            Line::Bad(text)
        } else {
            Line::Text(text)
        });
    }
    out.push(Line::Good(
        tr!("Растёт: +5 за погашенный кредит, +1 в месяц при платежах вовремя, ещё +1 в месяц, пока он ниже 50."),
    ));
    out.push(Line::Note(
        tr!("Падает: −8 за пропущенный платёж, −3 за месяц с минусом на счёте, −2 в месяц, если долги больше 90% имущества. Чем рейтинг выше, тем больше предел кредита. Ниже нуля и нечем платить — банкротство."),
    ));

    if !credit.log.is_empty() {
        out.push(titled(Sticker::Briefcase, Line::Heading(tr!("История"))));
        let last = credit.log.iter().rev().take(LOG);
        out.extend(last.map(|(day, text)| Line::Note(format!("{} — {text}", date(*day)))));
    }
    out
}

fn loan(out: &mut Vec<Line>, cash: f64, state: &State, l: &Loan, bank: &str) {
    let all = l.overdue() + l.balance;
    let text = tr!(
        "{loan} · {bank} · долг {debt} · {rate}\nплатёж {payment} — {day} · осталось {months} мес.",
        loan = l.kind.name(),
        bank,
        debt = money(l.balance),
        rate = percent(l.rate),
        payment = money(l.pay),
        day = date(l.next),
        months = l.left
    );
    let open = state.schedule == Some(l.id);
    let schedule = deed(tr!("График"), Deed::Schedule(l.id), Tone::chosen(open));
    out.push(Line::Entry(text, vec![schedule]));
    if l.missed > 0 {
        out.push(Line::Bad(tr!(
            "Просрочка: платежей {missed}, вместе с пенёй {sum}. Гасится целиком.",
            missed = l.missed,
            sum = money(l.overdue())
        )));
    }
    let mut pay = Vec::new();
    // часть — не меньше просрочки: меньшую сумму банк не примет
    let part = state.amount.max(l.overdue().ceil()).min(all);
    if part < all && cash >= part {
        let label = tr!("Погасить {sum}", sum = money(part));
        pay.push(deal(label, Finance::Repay(l.id, part), Tone::Template));
    }
    if cash >= all {
        let label = tr!("Погасить всё · {sum}", sum = money(all));
        pay.push(deal(label, Finance::Repay(l.id, all), Tone::Go));
    }
    out.push(if pay.is_empty() {
        Line::Note(tr!("На досрочное погашение не хватает денег."))
    } else {
        Line::Row(pay)
    });
    if open {
        out.extend(payments(l));
    }
}

/// Дата, платёж, из него проценты, остаток долга.
const PAYMENT: [f32; 4] = [120., 120., 120., 140.];

/// Ближайшие платежи по графику.
fn payments(l: &Loan) -> Vec<Line> {
    let head = [
        tr!("Дата"),
        tr!("Платёж"),
        tr!("Из него проценты"),
        tr!("Останется"),
    ];
    let mut out = vec![Line::Cells(head.map(String::from).into(), &PAYMENT, LIGHT)];
    let mut balance = l.balance;
    let mut rest = 0.0;
    let dates = l.left.saturating_sub(l.missed);
    for i in 0..dates {
        // просрочка гасится вместе с ближайшим платежом: он закрывает сразу несколько месяцев
        let steps = if i == 0 { l.missed + 1 } else { 1 };
        let mut interest = 0.0;
        for _ in 0..steps {
            let month = balance * l.rate / 12.0;
            balance -= balance.min(l.pay - month);
            interest += month;
        }
        rest += interest;
        if i < PAYMENTS {
            let due = if i == 0 { l.overdue() } else { 0.0 };
            out.push(Line::Cells(
                vec![
                    date(l.next + i * MONTH),
                    money(l.pay + due),
                    money(interest),
                    money(balance),
                ],
                &PAYMENT,
                bevy::color::Color::WHITE,
            ));
        }
    }
    let more = dates.saturating_sub(PAYMENTS);
    let more = if more > 0 {
        tr!("Ещё платежей: {count}. ", count = more)
    } else {
        String::new()
    };
    out.push(Line::Note(tr!(
        "{more}Процентов до конца срока: {sum}.",
        more,
        sum = money(rest)
    )));
    out
}

/// Свои банки компании.
pub fn own_banks(game: &Game) -> Vec<&OwnedBuilding> {
    let buildings = game.company().buildings.iter();
    buildings
        .filter(|b| b.vault.is_some() && !b.stored)
        .collect()
}

/// Раздел «Мой банк».
pub fn own(country: &Country, game: &Game, state: &State) -> (Vec<Line>, Vec<Line>) {
    let banks = own_banks(game);
    let shown = banks.iter().find(|b| Some(b.id) == state.own);
    let Some(building) = shown.or(banks.first()) else {
        let note = tr!("Своего банка нет. Его может построить компания со стадии ООО.");
        return (vec![Line::Note(note)], Vec::new());
    };
    let (id, credit) = (building.id, &game.company().credit);
    let vault = building
        .vault
        .as_ref()
        .expect("выбраны здания с хранилищем");
    let mut left = Vec::new();
    if banks.len() > 1 {
        for pair in banks.chunks(2) {
            let items = pair
                .iter()
                .map(|b| deed(place(country, b), Deed::Own(b.id), Tone::chosen(b.id == id)));
            left.push(Line::Row(items.collect()));
        }
    }
    let white = bevy::color::Color::WHITE;
    left.push(titled(Sticker::Bank, Line::Title(place(country, building))));
    left.push(Line::Tiles(vec![
        (money(vault.cash), tr!("в хранилище"), white),
        (money(vault.deposits), tr!("вклады жителей"), LIGHT),
        (
            money(vault.worth()),
            tr!("ваш капитал в банке"),
            crate::lines::GREEN,
        ),
    ]));
    left.push(Line::Tiles(vec![
        (money(vault.lent), tr!("выдано фирмам"), white),
        (money(vault.mortgages), tr!("выдано ипотеки"), white),
        (money(vault.free()), tr!("можно вывести"), LIGHT),
    ]));
    left.push(titled(Sticker::Money, Line::Heading(tr!("Хранилище"))));
    left.push(amount_field(state));
    left.push(Line::Row(vec![
        deal(
            tr!("Внести {sum}", sum = money(state.amount)),
            Finance::Vault(id, state.amount),
            Tone::Go,
        ),
        deal(
            tr!("Вывести {sum}", sum = money(state.amount)),
            Finance::Vault(id, -state.amount),
            Tone::Plain,
        ),
    ]));
    left.push(Line::Note(tr!("В хранилище остаётся не меньше {reserve}% вкладов. Из этих денег банк выдаёт кредиты; не хватит вкладчикам — доплатит компания.", reserve = num(RESERVE * 100.0, 0))));
    left.push(titled(Sticker::Chart, Line::Heading(tr!("Прибыль банка"))));
    let report = |name: String, r: &BankReport| {
        let profit = r.income - r.interest - r.lost - r.service;
        let text = tr!(
            "{period}: {profit} · проценты заёмщиков {income}, вкладчикам {interest}, невозвраты {lost}, расходы {service}",
            period = name,
            profit = money(profit),
            income = money(r.income),
            interest = money(r.interest),
            lost = money(r.lost),
            service = money(r.service)
        );
        if profit < 0.0 {
            Line::Bad(text)
        } else {
            Line::Good(text)
        }
    };
    left.push(report(tr!("За сутки"), &vault.today));
    left.push(report(tr!("С начала месяца"), &vault.month));
    if let Some(last) = &vault.last_month {
        left.push(report(tr!("Прошлый месяц"), last));
    }

    let mut right = vec![titled(Sticker::Coin, Line::Heading(tr!("Ставки отделов")))];
    let before = right.len();
    for (at, unit) in building.units() {
        let Some(rate) = unit.bank_rate() else {
            continue;
        };
        let state_rate = match unit.kind {
            UnitKind::BankDeposits => (credit.key - 0.025).max(0.01),
            UnitKind::BankLending => credit.key + 0.06,
            _ => credit.key + 0.03,
        };
        let edited = state.rate.filter(|(to, _)| *to == at).map(|(_, x)| x);
        let value = edited.unwrap_or(rate * 100.0);
        let mut line = field(
            format!("{}, %:", unit.kind.def().name),
            Field::BankRate(at),
            num(value, 2),
            &[("", 0.0); 0],
        );
        if let Line::Field { presets, .. } = &mut line {
            let step = |label: &str, by: f64| {
                deal(
                    label,
                    Finance::Rate(at, (rate + by).clamp(0.0, MAX_RATE)),
                    Tone::Plain,
                )
            };
            for by in [-0.5, 0.5] {
                let label = num(by, 1).comma().minus().plus().to_string();
                presets.push(step(&label, by / 100.0));
            }
            if let Some(edited) = edited {
                presets.push(deal(
                    tr!("Задать"),
                    Finance::Rate(at, edited / 100.0),
                    Tone::Go,
                ));
            }
        }
        right.push(line);
        right.push(Line::Note(match unit.kind {
            UnitKind::BankDeposits => tr!(
                "Обычная ставка вкладов — {rate}. Платите больше — жители понесут деньги вам.",
                rate = percent(state_rate)
            ),
            _ => tr!(
                "Обычная ставка — {rate}. Выше — берут реже и чаще не возвращают.",
                rate = percent(state_rate)
            ),
        }));
    }
    if right.len() == before {
        right.push(Line::Note(tr!(
            "В здании нет банковских отделов: поставьте «Вклады» или «Кредиты бизнесу»."
        )));
    }
    right.push(titled(
        Sticker::Briefcase,
        Line::Heading(tr!("Деньги для других компаний")),
    ));
    right.push(Line::Row(
        [0.0, 0.1, 0.25, 0.5]
            .map(|share| {
                let chosen = (vault.share - share).abs() < 0.001;
                let label = percent0(share);
                deal(label, Finance::Share(id, share), Tone::chosen(chosen))
            })
            .into(),
    ));
    right.push(Line::Note(
        tr!("Какую долю хранилища банк отдаёт под кредиты другим компаниям и на возврат их вкладов. Деньги переложит ближайший вечер."),
    ));
    right.push(Line::Text(tr!(
        "Сейчас свободно: {sum}",
        sum = money(vault.liquidity)
    )));
    let clients = |entries: &[di_core::finance::ClientEntry], what: &str| {
        let lines = entries.iter().map(|e| {
            let name = &game.world.companies[e.client.index()].name;
            Line::Text(super::pair(name, format!("{what} {}", money(e.amount))))
        });
        lines.collect::<Vec<_>>()
    };
    let mut list = clients(&vault.client_deposits, &tr!("вклад"));
    list.extend(clients(&vault.client_loans, &tr!("кредит, долг")));
    if list.is_empty() {
        list.push(Line::Note(tr!("Компаний среди клиентов нет.")));
    }
    right.extend(list);
    (left, right)
}

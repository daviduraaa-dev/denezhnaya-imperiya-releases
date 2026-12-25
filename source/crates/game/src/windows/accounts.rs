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
    format::{date, money},
};

use super::bank::{State, amount_field, interest};
use super::exchange::{Deed as Window, Tab, field, item, percent, titled};
use super::{Item, Line};
use crate::lines::{Field, Tone};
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
    let city = city.map_or("", |c| country.city(c).name.as_str());
    format!("{} №{} · {city}", b.kind.def().name, b.id.0)
}

/// Левый столбец: что можно оформить в выбранном банке.
fn offers(country: &Country, game: &Game, state: &State) -> Vec<Line> {
    let bank = state.chosen(country, game);
    let credit = &game.company().credit;
    let sum = state.amount;
    let mut out = vec![
        Line::Entry(
            format!(
                "→ Вы работаете с: {}\n{}",
                bank.name,
                match bank.loan {
                    Some(_) if bank.no_loan.is_none() =>
                        format!("Кредит бизнесу — до {}", money(bank.limit)),
                    _ => bank.about.into(),
                }
            ),
            vec![item("Другой банк", Window::Tab(Tab::Banks), Tone::Plain)],
        ),
        amount_field(state),
    ];
    let draft = |draft, label: String| {
        let tone = Tone::chosen(state.draft == Some(draft));
        deed(label, Deed::Draft(draft), tone)
    };

    out.push(titled(Sticker::Coin, Line::Heading("Открыть вклад".into())));
    let terms = DEPOSIT_TERMS.into_iter().zip(bank.deposits);
    let terms: Vec<_> = terms
        .filter_map(|(months, rate)| {
            let term = if months == 0 {
                "Без срока".into()
            } else {
                format!("{months} мес.")
            };
            let label = format!("{term} · {}", percent(rate?));
            Some(draft(Draft::Deposit(months), label))
        })
        .collect();
    out.push(if terms.is_empty() {
        Line::Note("Этот банк вкладов не принимает.".into())
    } else {
        Line::Row(terms)
    });

    out.push(titled(Sticker::Money, Line::Heading("Взять кредит".into())));
    let months = |list: &[u32], rate: f64, kind: fn(u32) -> Draft| {
        let terms = list.iter().map(|&months| {
            let pay = money(annuity(sum, rate, months));
            draft(kind(months), format!("{months} мес. · {pay}/мес."))
        });
        Line::Row(terms.collect())
    };
    out.push(match bank.loan {
        Some(rate) => months(&LOAN_TERMS, rate, Draft::Loan),
        None => Line::Note("Этот банк кредитов бизнесу не выдаёт.".into()),
    });

    out.push(titled(
        Sticker::Office,
        Line::Heading("Ипотека под здание".into()),
    ));
    match bank.mortgage {
        None => out.push(Line::Note(
            "Этот банк ипотеки не выдаёт. Она есть в государственном банке и в «Ипотечном доме»."
                .into(),
        )),
        Some(rate) => {
            out.push(months(&MORTGAGE_TERMS, rate, Draft::Mortgage));
            let free = pledges(game);
            let pledged = state.pledged(game);
            for b in free.iter().take(PLEDGES) {
                let most = (building_value(b) * bank.mortgage_share).floor();
                let label = format!("{} · даст до {}", place(country, b), money(most));
                let tone = Tone::chosen(pledged == Some(b.id));
                out.push(Line::Row(vec![deed(label, Deed::Pledge(b.id), tone)]));
            }
            out.push(Line::Note(match free.len() {
                0 => "Свободных зданий нет: заложить нечего.".into(),
                n if n > PLEDGES => format!(
                    "Показаны {PLEDGES} самых дорогих из {n}. Заложенное здание нельзя снести и продать."
                ),
                _ => "Заложенное здание нельзя снести и продать до погашения.".into(),
            }));
        }
    }
    if let Some(draft) = state.draft {
        // договор — сразу под суммой, чтобы его не искать внизу
        let check = check(country, game, state, &bank, draft);
        out.splice(2..2, check);
    }
    if credit.deposits.len() >= MAX_DEPOSITS || credit.loans.len() >= MAX_LOANS {
        out.push(Line::Note(format!(
            "Всего можно держать {MAX_DEPOSITS} вкладов и {MAX_LOANS} кредитов."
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
        Line::Heading(format!("Договор: {}", bank.name)),
    )];
    let mut refusal = (sum < MIN_AMOUNT).then(|| format!("Сумма — от {}", money(MIN_AMOUNT)));
    let sign = match draft {
        Draft::Deposit(months) => {
            let i = DEPOSIT_TERMS.iter().position(|&m| m == months);
            let Some(rate) = i.and_then(|i| bank.deposits[i]) else {
                return Vec::new();
            };
            refusal = refusal.or(bank.no_deposit.clone());
            if company.cash < sum {
                refusal = refusal.or(Some("Не хватает денег на счёте".into()));
            }
            out.push(Line::Text(if months == 0 {
                format!(
                    "{} под {} в год. За месяц накапает {}, снять можно в любой день.",
                    money(sum),
                    percent(rate),
                    money(interest(sum, rate, 1))
                )
            } else {
                format!(
                    "{} под {} в год на {months} мес. {} вернётся {}. Раньше срока — без процентов.",
                    money(sum),
                    percent(rate),
                    date(company.day + months * MONTH),
                    money(sum + interest(sum, rate, months))
                )
            }));
            Some((
                format!("Положить {}", money(sum)),
                Finance::Deposit(bank.bank, sum, months),
            ))
        }
        Draft::Loan(months) | Draft::Mortgage(months) => {
            let mortgage = matches!(draft, Draft::Mortgage(_));
            let rate = if mortgage { bank.mortgage } else { bank.loan };
            let Some(rate) = rate else {
                return Vec::new();
            };
            refusal = refusal.or(bank.no_loan.clone());
            let pledged = state.pledged(game).filter(|_| mortgage);
            let most = if mortgage {
                let pledged = pledged.and_then(|id| company.building(id));
                if let Some(b) = pledged {
                    out.push(Line::Text(format!("В залог: {}", place(country, b))));
                }
                pledged.map_or(0.0, |b| (building_value(b) * bank.mortgage_share).floor())
            } else {
                bank.limit
            };
            if sum > most {
                refusal = refusal.or(Some(format!("Банк даст не больше {}", money(most))));
            }
            let pay = annuity(sum, rate, months);
            let total = pay * f64::from(months);
            out.push(Line::Text(format!(
                "{} под {} в год на {months} мес.",
                money(sum),
                percent(rate)
            )));
            out.push(Line::Tiles(vec![
                (
                    money(pay),
                    "платёж в месяц".into(),
                    bevy::color::Color::WHITE,
                ),
                (money(total - sum), "переплата".into(), crate::lines::PINK),
                (money(total), "вернёте всего".into(), LIGHT),
            ]));
            out.push(Line::Note(format!(
                "Первый платёж — {}. Пропуск: рейтинг −8 и пеня {:.0}% платежа; {COLLECT_MISSED} месяца просрочки — банк продаст здание за полцены.",
                date(company.day + MONTH),
                MISSED_FEE * 100.0
            )));
            let contract = if mortgage {
                pledged.map(|id| Finance::Mortgage(bank.bank, sum, months, id))
            } else {
                Some(Finance::Borrow(bank.bank, sum, months))
            };
            contract.map(|c| (format!("Взять {}", money(sum)), c))
        }
    };
    if let Some(why) = refusal {
        out.push(Line::Bad(format!("Не оформят. {why}.")));
    } else if let Some((label, contract)) = sign {
        out.push(Line::Row(vec![deal(label, contract, Tone::Go)]));
    }
    out
}

/// Правый столбец: действующие договоры, рейтинг и история.
fn contracts(game: &Game, state: &State) -> Vec<Line> {
    let company = game.company();
    let credit = &company.credit;
    let mut out = vec![titled(Sticker::Coin, Line::Heading("Ваши вклады".into()))];
    let bank_name = |bank: &Option<di_core::finance::Partner>| {
        bank.as_ref().map_or("Государственный банк".into(), |b| {
            b.name.clone()
        })
    };
    for d in &credit.deposits {
        let early = d.ends.is_some_and(|ends| company.day < ends);
        let term = d.ends.map_or("без срока".into(), |ends| {
            format!("до {}", date(ends))
        });
        let label = if early {
            "Снять досрочно"
        } else {
            "Снять"
        };
        let earned = d.amount - d.paid_in;
        let earned = if early {
            format!("проценты {} — пропадут, если снять раньше", money(earned))
        } else {
            format!("проценты {}", money(earned))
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
        out.push(Line::Note("Вкладов нет.".into()));
    }

    out.push(titled(Sticker::Money, Line::Heading("Ваши кредиты".into())));
    for l in &credit.loans {
        loan(&mut out, company.cash, state, l, &bank_name(&l.bank));
    }
    if credit.loans.is_empty() {
        out.push(Line::Note("Кредитов нет.".into()));
    }
    if company.cash < 0.0 {
        out.push(Line::Bad(format!(
            "На счёте {}: госбанк покрывает минус под {} в год. Дней в минусе: {} из {COLLECT_OVERDRAFT_DAYS}, потом он продаст самое дорогое здание за полцены.",
            money(company.cash),
            percent(credit.overdraft_rate()),
            credit.overdraft_days
        )));
    } else {
        out.push(Line::Note(format!(
            "Если деньги уйдут в минус, госбанк покроет его под {} в год.",
            percent(credit.overdraft_rate())
        )));
    }

    let rating = format!("Кредитный рейтинг: {:.0} из 100", credit.rating.floor());
    out.push(titled(Sticker::Chart, Line::Heading(rating)));
    let debt = company.debt();
    let assets = game.world.net_worth(game.player) + debt;
    if debt > 0.0 {
        let share = debt / assets.max(1.0) * 100.0;
        let text = format!("Долги — {share:.0}% всего, что у вас есть");
        out.push(if share > 90.0 {
            Line::Bad(text)
        } else {
            Line::Text(text)
        });
    }
    out.push(Line::Good(
        "Растёт: +5 за погашенный кредит, +1 в месяц при платежах вовремя, ещё +1 в месяц, пока он ниже 50."
            .into(),
    ));
    out.push(Line::Note(
        "Падает: −8 за пропущенный платёж, −3 за месяц с минусом на счёте, −2 в месяц, если долги больше 90% имущества. Чем рейтинг выше, тем больше предел кредита. Ниже нуля и нечем платить — банкротство."
            .into(),
    ));

    if !credit.log.is_empty() {
        out.push(titled(Sticker::Briefcase, Line::Heading("История".into())));
        let last = credit.log.iter().rev().take(LOG);
        out.extend(last.map(|(day, text)| Line::Note(format!("{} — {text}", date(*day)))));
    }
    out
}

fn loan(out: &mut Vec<Line>, cash: f64, state: &State, l: &Loan, bank: &str) {
    let all = l.overdue() + l.balance;
    let text = format!(
        "{} · {bank} · долг {} · {}\nплатёж {} — {} · осталось {} мес.",
        l.kind.name(),
        money(l.balance),
        percent(l.rate),
        money(l.pay),
        date(l.next),
        l.left
    );
    let open = state.schedule == Some(l.id);
    let schedule = deed("График", Deed::Schedule(l.id), Tone::chosen(open));
    out.push(Line::Entry(text, vec![schedule]));
    if l.missed > 0 {
        out.push(Line::Bad(format!(
            "Просрочка: платежей {}, вместе с пенёй {}. Гасится целиком.",
            l.missed,
            money(l.overdue())
        )));
    }
    let mut pay = Vec::new();
    // часть — не меньше просрочки: меньшую сумму банк не примет
    let part = state.amount.max(l.overdue().ceil()).min(all);
    if part < all && cash >= part {
        let label = format!("Погасить {}", money(part));
        pay.push(deal(label, Finance::Repay(l.id, part), Tone::Template));
    }
    if cash >= all {
        let label = format!("Погасить всё · {}", money(all));
        pay.push(deal(label, Finance::Repay(l.id, all), Tone::Go));
    }
    out.push(if pay.is_empty() {
        Line::Note("На досрочное погашение не хватает денег.".into())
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
    let head = ["Дата", "Платёж", "Из него проценты", "Останется"];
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
        format!("Ещё платежей: {more}. ")
    } else {
        String::new()
    };
    out.push(Line::Note(format!(
        "{more}Процентов до конца срока: {}.",
        money(rest)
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
        let note = "Своего банка нет. Его может построить компания со стадии ООО.";
        return (vec![Line::Note(note.into())], Vec::new());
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
        (money(vault.cash), "в хранилище".into(), white),
        (money(vault.deposits), "вклады жителей".into(), LIGHT),
        (
            money(vault.worth()),
            "ваш капитал в банке".into(),
            crate::lines::GREEN,
        ),
    ]));
    left.push(Line::Tiles(vec![
        (money(vault.lent), "выдано фирмам".into(), white),
        (money(vault.mortgages), "выдано ипотеки".into(), white),
        (money(vault.free()), "можно вывести".into(), LIGHT),
    ]));
    left.push(titled(Sticker::Money, Line::Heading("Хранилище".into())));
    left.push(amount_field(state));
    left.push(Line::Row(vec![
        deal(
            format!("Внести {}", money(state.amount)),
            Finance::Vault(id, state.amount),
            Tone::Go,
        ),
        deal(
            format!("Вывести {}", money(state.amount)),
            Finance::Vault(id, -state.amount),
            Tone::Plain,
        ),
    ]));
    left.push(Line::Note(format!(
        "В хранилище остаётся не меньше {:.0}% вкладов. Из этих денег банк выдаёт кредиты; не хватит вкладчикам — доплатит компания.",
        RESERVE * 100.0
    )));
    left.push(titled(
        Sticker::Chart,
        Line::Heading("Прибыль банка".into()),
    ));
    let report = |name: &str, r: &BankReport| {
        let profit = r.income - r.interest - r.lost - r.service;
        let text = format!(
            "{name}: {} · проценты заёмщиков {}, вкладчикам {}, невозвраты {}, расходы {}",
            money(profit),
            money(r.income),
            money(r.interest),
            money(r.lost),
            money(r.service)
        );
        if profit < 0.0 {
            Line::Bad(text)
        } else {
            Line::Good(text)
        }
    };
    left.push(report("За сутки", &vault.today));
    left.push(report("С начала месяца", &vault.month));
    if let Some(last) = &vault.last_month {
        left.push(report("Прошлый месяц", last));
    }

    let mut right = vec![titled(
        Sticker::Coin,
        Line::Heading("Ставки отделов".into()),
    )];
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
            &format!("{}, %:", unit.kind.def().name),
            Field::BankRate(at),
            format!("{value:.2}"),
            &[],
        );
        if let Line::Field { presets, .. } = &mut line {
            let step = |label: &str, by: f64| {
                deal(
                    label,
                    Finance::Rate(at, (rate + by).clamp(0.0, MAX_RATE)),
                    Tone::Plain,
                )
            };
            presets.push(step("−0,5", -0.005));
            presets.push(step("+0,5", 0.005));
            if let Some(edited) = edited {
                presets.push(deal("Задать", Finance::Rate(at, edited / 100.0), Tone::Go));
            }
        }
        right.push(line);
        right.push(Line::Note(match unit.kind {
            UnitKind::BankDeposits => format!(
                "Обычная ставка вкладов — {}. Платите больше — жители понесут деньги вам.",
                percent(state_rate)
            ),
            _ => format!(
                "Обычная ставка — {}. Выше — берут реже и чаще не возвращают.",
                percent(state_rate)
            ),
        }));
    }
    if right.len() == before {
        right.push(Line::Note(
            "В здании нет банковских отделов: поставьте «Вклады» или «Кредиты бизнесу».".into(),
        ));
    }
    right.push(titled(
        Sticker::Briefcase,
        Line::Heading("Деньги для других компаний".into()),
    ));
    right.push(Line::Row(
        [0.0, 0.1, 0.25, 0.5]
            .map(|share| {
                let chosen = (vault.share - share).abs() < 0.001;
                let label = format!("{:.0}%", share * 100.0);
                deal(label, Finance::Share(id, share), Tone::chosen(chosen))
            })
            .into(),
    ));
    right.push(Line::Note(
        "Какую долю хранилища банк отдаёт под кредиты другим компаниям и на возврат их вкладов. Деньги переложит ближайший вечер."
            .into(),
    ));
    right.push(Line::Text(format!(
        "Сейчас свободно: {}",
        money(vault.liquidity)
    )));
    let clients = |entries: &[di_core::finance::ClientEntry], what: &str| {
        let lines = entries.iter().map(|e| {
            let name = &game.world.companies[e.client.index()].name;
            Line::Text(format!("{name}: {what} {}", money(e.amount)))
        });
        lines.collect::<Vec<_>>()
    };
    let mut list = clients(&vault.client_deposits, "вклад");
    list.extend(clients(&vault.client_loans, "кредит, долг"));
    if list.is_empty() {
        list.push(Line::Note("Компаний среди клиентов нет.".into()));
    }
    right.extend(list);
    (left, right)
}

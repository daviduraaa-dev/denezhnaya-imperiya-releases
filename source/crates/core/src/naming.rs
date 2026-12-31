//! Название компании, которое дал игрок.

use di_lang::{Key, Lang, Phrase, phrase, scoped};

use crate::finance::{Npc, Reply, bank_name};
use crate::{Company, Game};

/// Самое длинное название, знаков.
pub const NAME: usize = 20;

/// Название без лишних пробелов: 1–[`NAME`] видимых знаков, среди них хоть одна буква или цифра.
pub fn check(name: &str) -> Result<String, Phrase> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(Key("Введите название компании").into());
    }
    if name.chars().count() > NAME {
        return Err(phrase!("Название — до {name} знаков", name = NAME));
    }
    if name.chars().any(crate::net::hidden) || !name.chars().any(char::is_alphanumeric) {
        return Err(Key("В названии нужны буквы или цифры, без служебных символов").into());
    }
    Ok(name)
}

/// Название уже носит одна из компаний `others`. Сравниваются переводы на все языки: ответ не
/// зависит от того, на каком играет хозяин.
pub fn taken<'a>(name: &str, others: impl IntoIterator<Item = &'a Phrase>) -> bool {
    let name = name.to_lowercase();
    let same = |other: &Phrase| {
        let on = |&lang: &Lang| scoped(lang, || other.to_string()).to_lowercase() == name;
        Lang::ALL.iter().any(on)
    };
    others.into_iter().any(same)
}

/// Отказ: такое название уже есть.
pub fn refuse(name: String) -> Phrase {
    phrase!("Название «{name}» уже занято, выберите другое", name)
}

/// Тот же отказ, полученный от партии.
pub fn is_refusal(reason: &Phrase) -> bool {
    reason.is(Key("Название «{name}» уже занято, выберите другое"))
}

/// Название соперника: для новой партии заняты все, потому что боты появятся вместе с ней.
pub fn is_bot(name: &str) -> bool {
    let bots: Vec<_> = crate::bots::NAMES
        .iter()
        .map(|&n| Phrase::proper(n))
        .collect();
    taken(name, &bots) || is_corporation(name)
}

/// Название корпорации с биржи: она может стать соперником посреди партии.
fn is_corporation(name: &str) -> bool {
    let all: Vec<Phrase> = Npc::ALL.iter().map(|n| n.def().name.into()).collect();
    taken(name, &all)
}

/// Название, которое компании дала сама игра.
pub fn is_default(company: &Company) -> bool {
    company.name.is(Key("Моя компания")) || company.name.is(Key("Компания {nickname}"))
}

impl Game {
    pub(crate) fn rename(&mut self, name: &str) -> Reply {
        let name = check(name)?;
        let me = self.player.index();
        let others = self.world.companies.iter().enumerate();
        let others = others.filter(|(i, _)| *i != me).map(|(_, c)| &c.name);
        if taken(&name, others) || is_corporation(&name) {
            return Err(refuse(name));
        }
        self.world.companies[me].name = Phrase::raw(name.clone());
        // банк назван по владельцу, а договоры клиентов хранят это имя
        let bank = bank_name(&self.world.companies[me]);
        for company in &mut self.world.companies {
            for partner in company.credit.partners_mut() {
                if partner.account.owner == self.player {
                    partner.name = bank.clone();
                }
            }
        }
        Ok(phrase!("Компания теперь называется «{name}»", name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_tasks::{ComputeTaskPool, TaskPoolBuilder};

    #[test]
    fn names_in_five_languages_are_clean() {
        for good in [
            "Ёлки & Ко",
            "Müller, Œuvre d'été",
            "São João Ltda.",
            "¡Añil! 100%",
            "7",
            "{name}##x",
        ] {
            assert_eq!(check(good).unwrap(), good);
        }
        assert_eq!(check("  Две   сосны ").unwrap(), "Две сосны");
        assert_eq!(
            check("ш".repeat(NAME).as_str()).unwrap().chars().count(),
            NAME
        );
        let long = "ш".repeat(NAME + 1);
        for bad in ["", "   ", "\n", "—!?", "а\u{202e}б", "\u{200b}", &long] {
            assert!(check(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_taken_name_is_refused_in_any_case_and_language() {
        let others = [Phrase::raw("Альфа"), phrase!("Моя компания")];
        assert!(taken("альфа", &others));
        assert!(taken("МОЯ КОМПАНИЯ", &others));
        assert!(!taken("Альфа 2", &others));
        let bot = crate::bots::NAMES[0];
        assert!(is_bot(&bot.to_uppercase()));
        // бот на английском показан латиницей: так его тоже не назвать
        let latin = scoped(Lang::En, || Phrase::proper(bot).to_string());
        assert!(is_bot(&latin));
        // корпорация станет соперником под своим именем
        let npc = Phrase::from(Npc::ALL[0].def().name);
        let pool = ComputeTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(4).build());
        let mut game = Game::new(&crate::Country::new(pool), 1);
        for lang in Lang::ALL {
            let name = scoped(lang, || npc.to_string());
            assert!(is_bot(&name), "{name}");
            assert!(name.chars().count() > NAME || is_refusal(&game.rename(&name).unwrap_err()));
        }
        assert!(!is_bot("Моя компания"));
    }

    #[test]
    fn clients_see_the_new_name_of_the_bank() {
        use crate::finance::{AccountId, Deposit, Partner};
        let pool = ComputeTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(4).build());
        let mut game = Game::new(&crate::Country::new(pool), 1);
        let deposit = |owner| Deposit {
            id: 1,
            amount: 1.0,
            paid_in: 1.0,
            rate: 0.1,
            months: 0,
            ends: None,
            bank: Some(Partner {
                account: AccountId {
                    owner,
                    building: crate::BuildingId(1),
                },
                name: Phrase::raw("прежний"),
            }),
        };
        game.world
            .companies
            .push(Company::new(crate::CompanyStage::Sole));
        let client = &mut game.world.companies[1].credit;
        client.deposits = vec![deposit(crate::CompanyId(0)), deposit(crate::CompanyId(2))];
        game.rename("Ёлки").unwrap();
        let mut names = game.world.companies[1].credit.partners_mut();
        assert_eq!(names.next().unwrap().name.ru(), "Банк «Ёлки»");
        assert_eq!(names.next().unwrap().name.ru(), "прежний");
    }
}

//! Удаление партии из списка: вопрос с её названием и датами, затем корзина Windows.
use super::*;
use crate::shell;
use di_core::save::Store;

/// Партия, о которой спросили игрока.
pub(super) struct Erase {
    slot: Slot,
    /// Есть, пока файлы удаляются.
    job: Option<shell::Answer<Result<(), Phrase>>>,
}

impl Erase {
    pub fn ask(slot: Slot) -> Self {
        Self { slot, job: None }
    }

    /// Диск и Windows ждут в своём потоке.
    pub fn start(&mut self) {
        let slot = self.slot;
        self.job.get_or_insert_with(|| {
            shell::aside(move |owner| {
                let store = Store::new(saves_folder());
                let done = store.delete(slot, |files| shell::recycle(owner, files));
                done.map_err(Phrase::from)
            })
        });
    }
}

/// Удаление закончилось.
pub(super) fn receive(mut lobby: ResMut<Lobby>) {
    let Some(erase) = &lobby.erase else { return };
    let Some(job) = &erase.job else { return };
    let Some(result) = job.ready() else { return };
    let result = result.unwrap_or(Err(Key("Windows не ответила").into()));
    let slot = erase.slot;
    lobby.erase = None;
    let number = slot.number();
    let message = match result {
        Ok(()) => {
            if let Some(catalog) = &mut lobby.catalog {
                catalog.remove(slot);
                let last = catalog.sheets() - 1;
                lobby.sheet = lobby.sheet.min(last);
            }
            phrase!("Партия {number} удалена", number)
        }
        Err(reason) => {
            // что осталось на диске, знает только диск
            lobby.catalog = None;
            lobby.rescan = true;
            phrase!("Партия {number} не удалена. {reason}", number, reason)
        }
    };
    lobby.go(Page::Load);
    lobby.message = Some(message);
}

impl screen::Layout<'_> {
    pub(super) fn erase(&mut self, p: &mut ChildSpawnerCommands, lobby: &Lobby) {
        self.title(p, tr!("Удалить партию?"));
        let Some(erase) = &lobby.erase else { return };
        let entry = lobby.catalog.as_ref().and_then(|c| c.entry(erase.slot));
        let number = tr!("Партия {number}", number = erase.slot.number());
        match entry.map(|e| (&e.game, e.modified)) {
            Some((Ok(game), modified)) => {
                self.named(p, &game.logo, game.name.to_string());
                self.fact(p, number);
                self.fact(
                    p,
                    tr!("Дата в игре: {day}", day = di_core::format::date(game.day)),
                );
                self.saved(p, modified);
            }
            Some((Err(reason), modified)) => {
                self.fact(p, number);
                self.fact(p, tr!("Компания неизвестна: партия не открывается"));
                self.note(p, reason);
                self.saved(p, modified);
            }
            None => self.fact(p, number),
        }
        if erase.job.is_some() {
            self.note(p, tr!("Удаляем…"));
            return;
        }
        self.note(
            p,
            tr!("Все файлы этой партии попадут в корзину Windows. Пока корзину не очистили, их можно вернуть."),
        );
        p.spawn(Node {
            column_gap: px(8),
            ..default()
        })
        .with_children(|p| {
            // первая — «Отмена»: лишний Enter ничего не удалит
            self.button(p, Action::Page(Page::Load), tr!("Отмена"), true);
            self.button(p, Action::Erase, tr!("Удалить"), false);
        });
    }

    fn saved(&mut self, p: &mut ChildSpawnerCommands, modified: std::time::SystemTime) {
        if let Some([year, month, day, hour, minute]) = shell::local_time(modified) {
            let date = di_lang::calendar(year.into(), month.into(), day.into());
            let time = format!("{hour:02}:{minute:02}");
            self.fact(p, tr!("Записана {date} в {time}", date, time));
        }
    }
}

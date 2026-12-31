use super::*;
use bevy::tasks::{IoTaskPool, Task, futures::check_ready};
use di_core::format::{date, money};
use di_core::logo::{self, Logo};
use di_core::save::Store;
use di_lang::{Phrase, phrase};
use std::time::SystemTime;

/// Партий на одной странице списка.
pub(super) const PER_SHEET: usize = 5;

pub(super) struct Entry {
    pub modified: SystemTime,
    /// Содержимое партии или причина, почему она не открывается.
    pub game: Result<Summary, Phrase>,
}

pub(super) struct Summary {
    pub name: Phrase,
    pub day: u32,
    pub cash: f64,
    pub backup: bool,
    pub logo: Logo,
}

impl Summary {
    pub fn details(&self) -> String {
        format!("{}     /     {}", date(self.day), money(self.cash))
    }
}

/// Все партии в папке, от сохранённой последней к старым.
pub(super) struct Catalog {
    pub list: Vec<(Slot, Entry)>,
    /// Наименьший свободный номер — для новой партии.
    pub free: Slot,
}

impl Catalog {
    pub fn new(mut list: Vec<(Slot, Entry)>) -> Self {
        let free = (1..)
            .filter_map(Slot::from_number)
            .find(|n| list.iter().all(|(slot, _)| slot != n))
            .unwrap();
        list.sort_by_key(|(slot, e)| (std::cmp::Reverse(e.modified), *slot));
        Self { list, free }
    }

    pub fn latest(&self) -> Option<(Slot, &Summary)> {
        self.list
            .iter()
            .find_map(|(slot, e)| Some((*slot, e.game.as_ref().ok()?)))
    }

    pub fn entry(&self, slot: Slot) -> Option<&Entry> {
        let mut list = self.list.iter();
        list.find(|(s, _)| *s == slot).map(|(_, entry)| entry)
    }

    /// Партию удалили: её номер снова свободен.
    pub fn remove(&mut self, slot: Slot) {
        self.list.retain(|(s, _)| *s != slot);
        *self = Self::new(std::mem::take(&mut self.list));
    }

    pub fn sheets(&self) -> usize {
        self.list.len().div_ceil(PER_SHEET).max(1)
    }

    fn read(country: &Country) -> io::Result<Self> {
        let store = Store::new(saves_folder());
        let entry = |slot| {
            let save = match store.load(slot, country) {
                Ok(Some(save)) => Ok(save),
                Ok(None) => return None, // файл убрали, пока читался список
                Err(e) => Err(e.into()),
            };
            let mut path = store.path(slot);
            if save.as_ref().is_ok_and(|s| s.recovered) {
                path.add_extension("bak");
            }
            let modified = fs::metadata(path)
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            let game = save.map(|save| {
                let company = save.game.company();
                Summary {
                    name: company.name.clone(),
                    day: save.game.world.cities.day,
                    cash: company.cash,
                    backup: save.recovered,
                    logo: logo::read(&store.path(slot).with_extension("logos"))
                        .remove(&save.game.player)
                        .unwrap_or(Logo::standard(save.game.player)),
                }
            });
            Some((slot, Entry { modified, game }))
        };
        Ok(Self::new(
            store.slots()?.into_iter().filter_map(entry).collect(),
        ))
    }
}

#[derive(Resource)]
pub(super) struct Scan(Task<io::Result<Catalog>>);

pub(super) fn scan(mut commands: Commands, country: Arc<Country>) {
    let job = IoTaskPool::get().spawn(async move { Catalog::read(&country) });
    commands.insert_resource(Scan(job));
}

pub(super) fn receive(mut commands: Commands, job: Option<ResMut<Scan>>, mut lobby: ResMut<Lobby>) {
    if let Some(result) = job.and_then(|mut job| check_ready(&mut job.0)) {
        match result {
            Ok(catalog) => lobby.catalog = Some(catalog),
            // без списка нельзя начать новую: её номер может быть занят
            Err(e) => {
                lobby.message = Some(phrase!("Папка партий не читается. {reason}", reason = e))
            }
        }
        lobby.sheet = 0;
        lobby.dirty = true;
        lobby.selected = 0;
        commands.remove_resource::<Scan>();
    }
}

#[cfg(test)]
pub(super) fn ready(sec: u64) -> Entry {
    Entry {
        modified: SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(sec),
        game: Ok(Summary {
            name: Phrase::EMPTY,
            day: 0,
            cash: 0.0,
            backup: false,
            logo: Logo::default(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continue_skips_bad_files_and_new_game_gets_a_free_number() {
        let slot = |n| Slot::from_number(n).unwrap();
        let empty = Catalog::new(Vec::new());
        assert!(empty.latest().is_none());
        assert_eq!((empty.free, empty.sheets()), (slot(1), 1));

        let mut bad = ready(9);
        bad.game = Err(Phrase::EMPTY);
        let list = vec![
            (slot(1), ready(2)),
            (slot(2), bad),
            (slot(11), ready(3)),
            (slot(3), ready(1)),
            (slot(5), ready(1)),
            (slot(6), ready(1)),
        ];
        let c = Catalog::new(list);
        assert_eq!(c.latest().unwrap().0, slot(11));
        assert_eq!((c.free, c.sheets()), (slot(4), 2));
        let order: Vec<_> = c.list.iter().map(|(s, _)| s.number()).collect();
        assert_eq!(order, [2, 11, 1, 3, 5, 6]);

        let mut c = c;
        c.remove(slot(3));
        assert!(c.entry(slot(3)).is_none() && c.entry(slot(2)).is_some());
        assert_eq!((c.free, c.sheets(), c.list.len()), (slot(3), 1, 5));
    }
}

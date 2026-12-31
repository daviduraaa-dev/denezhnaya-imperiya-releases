//! «Ваша компания»: название и логотип до начала новой партии или до входа в чужую. Последний
//! выбор хранится в `company.json` и подставляется в следующий раз.
use super::*;
use crate::{logo, shell};
use bevy::log::warn;
use di_core::{
    logo::{COLORS, ICONS, Logo},
    naming,
};

/// Какой игрок хочет видеть новую компанию.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Identity {
    /// `None` — название по умолчанию: оно меняется вместе с языком игры.
    pub name: Option<String>,
    pub logo: Logo,
}

/// Что будет после страницы «Ваша компания».
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Next {
    /// Настройки новой одиночной партии.
    #[default]
    Setup,
    /// Новая партия для друзей.
    Host,
    /// Назад к адресу и коду.
    Join,
}

/// Окно выбора файла и чтение картинки идут в своём потоке. `None` внутри — игрок передумал.
pub type Picking = shell::Answer<Option<Result<Logo, Phrase>>>;

/// Открыть окно выбора файла.
pub fn pick() -> Picking {
    // `--logo-file картинка` — проверка без человека: окно Windows нажать некому
    let mut args = std::env::args().skip_while(|a| a != "--logo-file");
    if let Some(file) = args.nth(1) {
        return shell::aside(move |_| Some(logo::from_file(file.as_ref())));
    }
    shell::aside(|owner| match shell::choose_picture(owner) {
        Ok(file) => file.map(|file| logo::from_file(&file)),
        Err(e) => Some(Err(phrase!(
            "Окно выбора файла не открылось. {reason}",
            reason = e
        ))),
    })
}

/// Чем кончился выбор, если он кончился.
pub fn picked(picking: &mut Option<Picking>) -> Option<Result<Logo, Phrase>> {
    let result = picking.as_ref()?.ready()?;
    *picking = None;
    // поток сломался на этой картинке
    let broken = Key("Картинка повреждена или записана необычным способом");
    result.unwrap_or(Some(Err(broken.into())))
}

#[derive(Serialize, Deserialize)]
struct Record {
    name: Option<String>,
    logo: Vec<u8>,
}

#[derive(Default)]
pub(super) struct Draft {
    pub next: Next,
    /// То, что набрал игрок.
    pub name: Option<String>,
    pub logo: Logo,
    /// Цвет, в котором показаны готовые значки.
    pub color: u8,
    pub picking: Option<Picking>,
}

impl Draft {
    fn path() -> PathBuf {
        saves_folder().join("company.json")
    }

    pub fn read() -> Self {
        let file = fs::read(Self::path()).ok();
        let record = file.and_then(|bytes| serde_json::from_slice::<Record>(&bytes).ok());
        let Some(record) = record else {
            return Self::default();
        };
        let logo = Logo::read(&record.logo).unwrap_or_default();
        Self {
            name: record.name.and_then(|n| naming::check(&n).ok()),
            color: match logo {
                Logo::Ready { color, .. } => color,
                Logo::Own(_) => 0,
            },
            logo,
            ..Self::default()
        }
    }

    fn save(&self, chosen: &Identity) {
        // проверки кода не пишут в папку проекта
        if cfg!(test) {
            return;
        }
        let record = Record {
            name: chosen.name.clone(),
            logo: chosen.logo.to_bytes(),
        };
        let write = || -> io::Result<()> {
            fs::create_dir_all(saves_folder())?;
            let tmp = Self::path().with_extension(format!("{}.tmp", std::process::id()));
            fs::write(&tmp, serde_json::to_vec(&record)?)?;
            fs::rename(tmp, Self::path())
        };
        // партии это не мешает: в следующий раз название придётся набрать снова
        if let Err(e) = write() {
            warn!("Название компании не запомнилось. {e}");
        }
    }

    /// Название, которое компания получит сама.
    fn default_name(&self, profile: &Profile) -> String {
        match self.next {
            Next::Setup => tr!("Моя компания"),
            Next::Host => tr!("Компания {nickname}", nickname = profile.host_name()),
            Next::Join => match net::check_nickname(&profile.name) {
                Ok(nickname) => tr!("Компания {nickname}", nickname),
                Err(_) => tr!("Моя компания"),
            },
        }
    }

    pub fn shown(&self, profile: &Profile) -> String {
        let name = self.name.clone();
        name.unwrap_or_else(|| self.default_name(profile))
    }

    /// Проверить название.
    pub fn checked(&self, profile: &Profile) -> Result<Identity, Phrase> {
        let default = self.default_name(profile);
        let name = match &self.name {
            Some(name) if name.trim() != default => {
                let name = naming::check(name)?;
                if naming::is_bot(&name) {
                    return Err(naming::refuse(name));
                }
                Some(name)
            }
            _ => None,
        };
        Ok(Identity {
            name,
            logo: self.logo.clone(),
        })
    }

    /// Проверить и запомнить на следующий раз.
    pub fn accept(&mut self, profile: &Profile) -> Result<Identity, Phrase> {
        let chosen = self.checked(profile)?;
        self.name.clone_from(&chosen.name);
        self.save(&chosen);
        Ok(chosen)
    }
}

/// Игрок выбрал файл — или файл не подошёл.
pub(super) fn receive(mut lobby: ResMut<Lobby>) {
    let company = &mut lobby.bypass_change_detection().company;
    let waiting = company.picking.is_some();
    match picked(&mut company.picking) {
        Some(Ok(logo)) => {
            lobby.company.logo = logo;
            lobby.message = None;
        }
        Some(Err(reason)) => lobby.message = Some(reason),
        // передумал: снова видна кнопка
        None if waiting && lobby.company.picking.is_none() => {}
        None => return,
    }
    lobby.dirty = true;
}

impl screen::Layout<'_> {
    pub(super) fn company(&mut self, p: &mut ChildSpawnerCommands, lobby: &Lobby) {
        let draft = &lobby.company;
        self.title(p, tr!("Ваша компания"));
        let name = draft.shown(&lobby.network.profile);
        self.field(p, friends::Field::Company, tr!("Название"), &name);
        let row = || Node {
            column_gap: px(8),
            row_gap: px(8),
            align_items: AlignItems::Center,
            ..default()
        };
        p.spawn(row()).with_children(|p| {
            self.logo(p, &draft.logo, 84.);
            p.spawn(Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.,
                flex_basis: px(0),
                row_gap: px(6),
                ..default()
            })
            .with_children(|p| {
                let upload = if draft.picking.is_some() {
                    tr!("Выбираем файл…")
                } else {
                    tr!("Загрузить свой логотип")
                };
                self.button(p, Action::Upload, upload, false);
                self.note(p, tr!("PNG или JPEG, лучше квадратный"));
            });
        });
        p.spawn(Node {
            flex_wrap: FlexWrap::Wrap,
            ..row()
        })
        .with_children(|p| {
            for (i, logo) in (0..ICONS).zip(logo::icons(draft.color)) {
                let chosen = draft.logo == logo;
                self.tile(p, Action::Icon(i), None, (58., 58.), chosen, Some(&logo));
            }
        });
        p.spawn(row()).with_children(|p| {
            for i in 0..COLORS {
                let chosen = matches!(draft.logo, Logo::Ready { color, .. } if color == i);
                let tint = Some(logo::tint(i));
                self.tile(p, Action::Tint(i), tint, (42., 28.), chosen, None);
            }
        });
        if draft.next == Next::Join {
            self.note(
                p,
                tr!("Так будет выглядеть новая компания. Если вы уже играли в этой партии, ваша компания останется прежней."),
            );
        }
        let (next, back) = match draft.next {
            Next::Setup => (tr!("Дальше"), Page::Home),
            Next::Host => (tr!("Открыть партию"), Page::Friends),
            Next::Join => (tr!("Готово"), Page::Join),
        };
        p.spawn(row()).with_children(|p| {
            self.button(p, Action::Named, next, true);
            self.button(p, Action::Page(back), tr!("Назад"), false);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_is_checked_before_the_game() {
        let profile = Profile {
            name: "Боб".into(),
            ..Profile::default()
        };
        let mut draft = Draft::default();
        assert_eq!(draft.shown(&profile), "Моя компания");
        // название по умолчанию остаётся фразой: оно переводится вместе с игрой
        assert_eq!(draft.checked(&profile).unwrap(), Identity::default());
        draft.next = Next::Join;
        assert_eq!(draft.shown(&profile), "Компания Боб");
        draft.name = Some("Компания Боб".into());
        assert_eq!(draft.checked(&profile).unwrap().name, None);
        draft.name = Some("  Две   сосны ".into());
        let chosen = draft.checked(&profile).unwrap();
        assert_eq!(chosen.name.as_deref(), Some("Две сосны"));
        for (name, words) in [("  ", "Введите название"), ("медный ВСАДНИК", "занято")]
        {
            draft.name = Some(name.into());
            let reason = draft.checked(&profile).unwrap_err().ru();
            assert!(reason.contains(words), "{reason}");
        }
    }

    #[test]
    fn a_crashed_or_cancelled_choice_ends_the_waiting() {
        let mut picking = Some(shell::aside(|_| None));
        while picking.is_some() {
            assert!(picked(&mut picking).is_none());
        }
        let mut picking: Option<Picking> =
            Some(shell::aside(|_| std::panic::resume_unwind(Box::new(()))));
        let reason = loop {
            if let Some(result) = picked(&mut picking) {
                break result.unwrap_err();
            }
        };
        assert!(reason.ru().contains("повреждена") && picking.is_none());
    }
}

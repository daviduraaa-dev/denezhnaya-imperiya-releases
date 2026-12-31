//! Игра по сети в меню: имя игрока, открыть партию для друзей, найти чужую и войти.
//! Строка ввода — обычная кнопка: пока она выбрана, буквы с клавиатуры идут в неё.
use super::*;
use bevy::{
    input::{ButtonState, keyboard::KeyboardInput},
    tasks::{IoTaskPool, Task, futures::check_ready},
};
use di_core::{
    command::Token,
    naming::NAME,
    net::{self, Found},
};
use di_lang::{Key, Phrase, phrase, tr};
use std::time::Duration;

/// Как игрока знают хозяева партий. Ключ не показывается: по нему хозяин отличает игрока от того,
/// кто назвался его именем.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    pub token: Token,
    /// Последний адрес, введённый игроком.
    pub address: String,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: String::new(),
            token: net::new_token(),
            address: String::new(),
        }
    }
}

impl Profile {
    fn path() -> PathBuf {
        saves_folder().join("network.json")
    }

    pub fn read() -> Self {
        let file = fs::read(Self::path()).ok();
        file.and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Имя, под которым открывают партию.
    pub fn host_name(&self) -> String {
        net::check_nickname(&self.name).unwrap_or_else(|_| tr!("Хозяин"))
    }

    /// Без записанного ключа игрок не вернётся в свою компанию.
    pub fn save(&self) -> Result<(), Phrase> {
        let write = || {
            fs::create_dir_all(saves_folder())?;
            let tmp = Self::path().with_extension(format!("{}.tmp", std::process::id()));
            fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
            fs::rename(tmp, Self::path())
        };
        write()
            .map_err(|e: io::Error| phrase!("Не удалось записать имя игрока. {reason}", reason = e))
    }
}

/// Сеть только внутри этого компьютера: `--net-local` и все проверки без человека.
pub fn local_only() -> bool {
    std::env::args().any(|a| a == "--net-local" || is_check(&a))
}

/// Как открывается партия.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Friends {
    /// Одиночная игра.
    #[default]
    Closed,
    /// Своя партия, сразу открытая для друзей.
    Host,
    Join {
        address: String,
        code: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Field {
    Name,
    Address,
    Code,
    /// Название своей компании.
    Company,
}

#[derive(Default)]
pub(super) struct Network {
    pub profile: Profile,
    pub code: String,
    pub found: Vec<Found>,
    search: Option<Task<io::Result<Vec<Found>>>>,
    /// Когда искать снова, с.
    next: f32,
}

impl Network {
    pub fn read() -> Self {
        Self {
            profile: Profile::read(),
            ..Self::default()
        }
    }

    pub fn text(&mut self, field: Field) -> &mut String {
        match field {
            Field::Name => &mut self.profile.name,
            Field::Address => &mut self.profile.address,
            Field::Code => &mut self.code,
            Field::Company => unreachable!("название — в `Draft`"),
        }
    }
}

fn limit(field: Field) -> usize {
    match field {
        Field::Name => 20,
        Field::Address => 60,
        Field::Code => 9,
        Field::Company => NAME,
    }
}

/// Буквы идут в выбранную строку ввода.
pub(super) fn typing(
    mut lobby: ResMut<Lobby>,
    mut input: MessageReader<KeyboardInput>,
    buttons: Query<&screen::Button>,
) {
    let chosen = buttons.iter().find(|b| b.index == lobby.selected);
    let Some(Action::Type(field)) = chosen.map(|b| b.action) else {
        input.clear();
        return;
    };
    for key in input.read().filter(|k| k.state == ButtonState::Pressed) {
        let erase = key.key_code == KeyCode::Backspace;
        let typed = key.text.as_deref().unwrap_or_default();
        let typed: String = typed.chars().filter(|c| !c.is_control()).collect();
        if !erase && typed.is_empty() {
            continue;
        }
        let lobby = &mut *lobby;
        let text = match field {
            // название по умолчанию набранное заменяет целиком
            Field::Company => lobby.company.name.get_or_insert_default(),
            field => lobby.network.text(field),
        };
        if erase {
            text.pop();
        } else {
            let free = limit(field).saturating_sub(text.chars().count());
            text.extend(typed.chars().take(free));
        }
        lobby.dirty = true;
    }
}

/// Пока открыта страница входа, партии в сети ищутся снова и снова.
pub(super) fn search(mut lobby: ResMut<Lobby>, time: Res<Time<Real>>) {
    if lobby.page != Page::Join {
        return;
    }
    let now = time.elapsed_secs();
    let network = &mut lobby.bypass_change_detection().network;
    let Some(task) = &mut network.search else {
        if now >= network.next {
            let find = || net::discover(Duration::from_millis(600), local_only());
            network.search = Some(IoTaskPool::get().spawn(async move { find() }));
        }
        return;
    };
    let Some(result) = check_ready(task) else {
        return;
    };
    network.search = None;
    network.next = now + 2.0;
    // без сети список просто пуст: адрес можно ввести руками
    let found = result.unwrap_or_default();
    if network.found != found {
        // первая найденная партия выбирается сама; потом выбранная строка остаётся выбранной,
        // хотя список над ней вырос или сократился
        let (old, new) = (shown(&network.found), shown(&found));
        network.found = found;
        let untouched = old == 0 && lobby.selected == 0 && lobby.network.code.is_empty();
        lobby.selected = if untouched {
            0
        } else {
            (lobby.selected + new).saturating_sub(old)
        };
        lobby.dirty = true;
    }
}

/// Больше партий на странице не помещается.
const SHOWN: usize = 4;

pub(super) fn shown(found: &[Found]) -> usize {
    found.len().min(SHOWN)
}

impl screen::Layout<'_> {
    pub(super) fn field(
        &mut self,
        p: &mut ChildSpawnerCommands,
        field: Field,
        name: String,
        text: &str,
    ) {
        let text = if text.is_empty() {
            tr!("введите здесь")
        } else {
            text.to_owned()
        };
        self.button(p, Action::Type(field), format!("{name}     {text}"), false);
    }

    pub(super) fn friends(&mut self, p: &mut ChildSpawnerCommands, lobby: &Lobby) {
        self.title(p, tr!("Игра по сети"));
        self.field(p, Field::Name, tr!("Ваше имя"), &lobby.network.profile.name);
        let latest = lobby.catalog.as_ref().and_then(Catalog::latest);
        if let Some((slot, game)) = latest {
            let name = tr!("Открыть для друзей: {name}", name = &game.name);
            self.button(p, Action::Host(slot), &name, false);
        }
        self.button(p, Action::HostNew, tr!("Новая партия для друзей"), false);
        self.button(p, Action::Page(Page::Join), tr!("Подключиться"), true);
        self.note(
            p,
            tr!("Партию считает и хранит компьютер хозяина. Он же задаёт всем скорость и паузу."),
        );
        self.button(p, Action::Page(Page::Home), tr!("Назад"), false);
    }

    pub(super) fn join(&mut self, p: &mut ChildSpawnerCommands, lobby: &Lobby) {
        let network = &lobby.network;
        self.title(p, tr!("Подключиться"));
        for (i, game) in network.found.iter().take(SHOWN).enumerate() {
            let mut name = tr!(
                "{host} · игроков {players}",
                host = &game.host,
                players = game.players
            );
            if !game.same_version {
                name += &tr!(" · другая версия");
            }
            self.button(p, Action::Found(i), &name, false);
        }
        if network.found.is_empty() {
            self.note(
                p,
                tr!("Ищем партии в локальной сети… Адрес можно ввести самому."),
            );
        }
        self.field(p, Field::Address, tr!("Адрес"), &network.profile.address);
        self.field(p, Field::Code, tr!("Код входа"), &network.code);
        let company = &lobby.company;
        let name = tr!(
            "Компания     {name}",
            name = company.shown(&network.profile)
        );
        self.with_logo(p, Action::Company, &company.logo, name);
        self.button(p, Action::Join, tr!("Войти"), true);
        self.button(p, Action::Page(Page::Friends), tr!("Назад"), false);
    }
}

/// Проверить ввод и запомнить игрока; `Err` — что показать под кнопками.
pub(super) fn join(network: &mut Network) -> Result<Friends, Phrase> {
    let friends = checked(network)?;
    network.profile.save()?;
    Ok(friends)
}

pub(super) fn checked(network: &mut Network) -> Result<Friends, Phrase> {
    let profile = &mut network.profile;
    profile.name = net::check_nickname(&profile.name)?;
    profile.address = profile.address.trim().into();
    if profile.address.is_empty() {
        return Err(Key("Выберите партию из списка или введите адрес").into());
    }
    if network.code.chars().filter(|c| c.is_alphanumeric()).count() != net::CODE {
        return Err(Key("Код входа — 8 букв и цифр. Его называет хозяин партии").into());
    }
    Ok(Friends::Join {
        address: profile.address.clone(),
        code: network.code.clone(),
    })
}

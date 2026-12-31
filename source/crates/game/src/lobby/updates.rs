//! Обновление игры из лаунчера. Скачивает и ставит `di_loader` — тот же код, что в загрузчике.
//! Работа идёт в своём потоке: она часами ждёт сеть, а в пуле Bevy заняла бы место чтения картинок.
//! Лаунчер заменяет и собственный exe: Windows даёт переименовать запущенный файл, поэтому
//! прежний отодвигается, новый встаёт на его место и открывается вместо него.
use super::{screen::*, *};
use di_lang::{Key, Phrase, num, phrase, tr};
use di_loader::update::{self, LAUNCHER, Meter, Release, Stage, megabytes, show_version};
use std::{
    mem,
    sync::{Mutex, MutexGuard, PoisonError},
    thread::{self, JoinHandle},
    time::Duration,
};

/// Ключ, с которым обновлённый лаунчер открывает прежний.
const UPDATED: &str = "--updated";

#[derive(Debug, PartialEq)]
enum State {
    /// Сборка из исходников или неполная установка: обновлять нечего.
    Off,
    Checking,
    Current,
    /// Не удалось узнать о новой версии: например, нет сети.
    Unknown(Phrase),
    Ready,
    Loading(Stage),
    Failed(Phrase),
}

enum News {
    Checked(Result<Option<Found>, Phrase>),
    Stage(Stage),
    Done(Result<(), Phrase>),
}

#[derive(Clone)]
struct Found {
    release: Release,
    changes: Vec<String>,
}

/// Общее у окна и рабочего потока.
#[derive(Default)]
struct Desk {
    cancelled: bool,
    /// Файлы меняются прямо сейчас: останавливать нельзя.
    swapping: bool,
    news: Option<News>,
}

fn open(desk: &Mutex<Desk>) -> MutexGuard<'_, Desk> {
    desk.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) struct Updates {
    dir: PathBuf,
    state: State,
    found: Option<Found>,
    meter: Meter,
    /// «45 из 127 МБ» и скорость.
    amount: Phrase,
    /// Сама начинает не больше раза за запуск: после отмены или ошибки решает игрок.
    tried: bool,
    /// Лаунчер только что обновился.
    updated: bool,
    desk: Arc<Mutex<Desk>>,
    thread: Option<JoinHandle<()>>,
}

impl Updates {
    pub fn start(dir: PathBuf) -> Self {
        let mut updates = Self {
            state: State::Off,
            found: None,
            meter: Meter::default(),
            amount: Phrase::EMPTY,
            tried: false,
            updated: std::env::args().any(|arg| arg == UPDATED),
            desk: Arc::default(),
            thread: None,
            dir,
        };
        if update::installed(&updates.dir).is_some() {
            updates.check();
        }
        updates
    }

    pub fn check(&mut self) {
        self.state = State::Checking;
        self.begin(|dir, _| News::Checked(look(dir)));
    }

    pub fn install(&mut self) {
        let Some(Found { release, .. }) = self.found.clone() else {
            return;
        };
        self.tried = true;
        self.meter = Meter::default();
        self.amount = phrase!("Соединяемся с сервером");
        self.state = State::Loading(Stage::Download(0));
        self.begin(move |dir, desk| {
            let mut report = |stage| {
                let mut desk = open(desk);
                if desk.cancelled {
                    return false;
                }
                desk.swapping = stage == Stage::Swap;
                desk.news = Some(News::Stage(stage));
                true
            };
            // Пока лаунчер был открыт, могла выйти ещё одна версия: архив на сервере уже её.
            let site = match update::site() {
                Ok(site) => site,
                Err(text) => return News::Done(Err(text)),
            };
            match update::latest(&site) {
                Ok(now) if now == release => {
                    News::Done(update::update(dir, &site, &release, &mut report))
                }
                Ok(_) => News::Checked(look(dir)),
                Err(text) => News::Done(Err(text)),
            }
        });
    }

    fn begin(&mut self, work: impl FnOnce(&Path, &Mutex<Desk>) -> News + Send + 'static) {
        let before = self.thread.take();
        let dir = self.dir.clone();
        let desk = Arc::<Mutex<Desk>>::default();
        self.desk = desk.clone();
        self.thread = Some(thread::spawn(move || {
            // Остановленная загрузка ещё держит папку игры, пока не дождётся ответа сервера.
            if let Some(before) = before {
                let _ = before.join();
            }
            let news = work(&dir, &desk);
            let mut desk = open(&desk);
            desk.swapping = false;
            // «Загрузка остановлена» — не ошибка: игрок сам её остановил.
            if !(desk.cancelled && matches!(news, News::Done(Err(_)))) {
                desk.news = Some(news);
            }
        }));
    }

    /// Останавливает загрузку, скачанное остаётся. `false` — файлы уже меняются, надо подождать.
    pub fn stop(&mut self) -> bool {
        {
            let mut desk = open(&self.desk);
            if desk.swapping {
                return false;
            }
            desk.cancelled = true;
            desk.news = None;
        }
        if matches!(self.state, State::Loading(_)) {
            self.state = State::Ready;
        }
        true
    }

    /// Есть о чём сообщить на первой странице.
    pub fn is_notable(&self) -> bool {
        self.has_new() || self.updated && self.state != State::Off
    }

    pub fn has_new(&self) -> bool {
        use self::State::*;
        matches!(self.state, Ready | Loading(_) | Failed(_))
    }

    fn title(&self) -> String {
        let version = self.found.as_ref().map(|f| show_version(f.release.version));
        let version = version.unwrap_or_default();
        match &self.state {
            State::Ready => tr!("Вышла версия {version}", version),
            State::Loading(Stage::Download(_)) => tr!("Скачиваем версию {version}", version),
            State::Loading(Stage::Unpack(_)) => tr!("Распаковываем обновление"),
            State::Loading(Stage::Swap) => tr!("Ставим новую версию"),
            State::Failed(_) => tr!("Версия {version} не установлена", version),
            _ if self.updated => tr!(
                "Установлена версия {version}",
                version = env!("CARGO_PKG_VERSION")
            ),
            State::Checking => tr!("Проверяем обновления"),
            State::Current => tr!("У вас последняя версия"),
            State::Unknown(_) => tr!("Не удалось узнать об обновлениях"),
            State::Off => tr!("Версия {version}", version = env!("CARGO_PKG_VERSION")),
        }
    }

    fn text(&self) -> String {
        match &self.state {
            State::Ready => {
                let size = self.found.as_ref().map_or(0, |f| f.release.size);
                let size = megabytes(size);
                tr!(
                    "Скачать {size} МБ. Партии и настройки останутся.",
                    size = num(size, 0)
                )
            }
            // Скорость в загрузчике на своей строке, здесь — рядом.
            State::Loading(Stage::Download(_)) => self.amount.to_string().replace('\n', "   ·   "),
            State::Loading(Stage::Unpack(_)) => tr!("Осталось совсем немного"),
            State::Loading(Stage::Swap) => tr!("Лаунчер сейчас откроется заново"),
            State::Failed(text) => text.to_string(),
            State::Unknown(text) => tr!("{reason} Играть можно и без этого.", reason = text),
            _ if self.updated => tr!("Партии и настройки на месте."),
            _ => String::new(),
        }
    }

    /// Кнопки уведомления (`home`) или страницы «Обновления».
    fn buttons(&self, home: bool) -> Vec<(Action, Key, bool)> {
        let main = match &self.state {
            State::Ready => Some((Action::Update, Key("Обновить"), true)),
            State::Failed(_) => Some((Action::Update, Key("Повторить"), true)),
            State::Loading(Stage::Swap) => None,
            State::Loading(_) => Some((Action::StopUpdate, Key("Остановить"), false)),
            State::Current | State::Unknown(_) if !home => {
                Some((Action::CheckUpdate, Key("Проверить ещё раз"), false))
            }
            _ => None,
        };
        let changes = home && self.is_notable() && !matches!(self.state, State::Loading(_));
        let changes = changes.then_some((Action::Page(Page::News), Key("Что нового"), false));
        main.into_iter().chain(changes).collect()
    }

    /// Доля сделанного; `None` — полоса не нужна.
    fn progress(&self) -> Option<f32> {
        let State::Loading(stage) = self.state else {
            return None;
        };
        let size = self.found.as_ref().map_or(1, |f| f.release.size.max(1));
        Some(match stage {
            Stage::Download(done) => (done as f64 / size as f64) as f32,
            Stage::Unpack(done) => done,
            Stage::Swap => 1.,
        })
    }
}

/// Окно закрыли: загрузку бросаем, а начатую замену файлов дожидаемся.
impl Drop for Updates {
    fn drop(&mut self) {
        if !self.stop()
            && let Some(thread) = self.thread.take()
        {
            let _ = thread.join();
        }
    }
}

fn look(dir: &Path) -> Result<Option<Found>, Phrase> {
    update::tidy(dir);
    let site = update::site()?;
    let release = update::latest(&site)?;
    if update::installed(dir) >= Some(release.version) {
        return Ok(None);
    }
    let changes = update::changes(&site, release.version);
    Ok(Some(Found { release, changes }))
}

fn folder() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    exe.parent().unwrap_or(&exe).into()
}

pub(super) fn start() -> Updates {
    Updates::start(folder())
}

/// Первым делом при запуске: если прошлое обновление оборвалось посреди замены файлов, возвращает
/// прежнюю версию. `true` — вместо этого лаунчера открыт прежний.
pub fn repaired() -> bool {
    let dir = folder();
    for _ in 0..10 {
        match update::repair(&dir) {
            Ok(false) => return false,
            Ok(true) => return Command::new(dir.join(LAUNCHER)).spawn().is_ok(),
            // Обновление как раз идёт в другом окне.
            Err(_) => thread::sleep(Duration::from_millis(300)),
        }
    }
    false
}

/// Принимает новости рабочего потока.
pub(super) fn follow(
    mut lobby: ResMut<Lobby>,
    prefs: Res<Preferences>,
    mut exit: MessageWriter<AppExit>,
) {
    let page = lobby.page;
    let Some(updates) = &mut lobby.updates else {
        return;
    };
    let before = mem::discriminant(&updates.state);
    let buttons = updates.buttons(page == Page::Home);
    let phase = |state: &State| match state {
        State::Loading(stage) => Some(mem::discriminant(stage)),
        _ => None,
    };
    let stage = phase(&updates.state);
    let news = {
        let mut desk = open(&updates.desk);
        // Перезапуск подождёт: он потерял бы непринятый выбор в настройках.
        let wait = page == Page::Settings && matches!(desk.news, Some(News::Done(Ok(()))));
        if wait { None } else { desk.news.take() }
    };
    match news {
        Some(News::Checked(Ok(None))) => updates.state = State::Current,
        Some(News::Checked(Ok(found))) => {
            updates.found = found;
            updates.state = State::Ready;
        }
        Some(News::Checked(Err(text))) => updates.state = State::Unknown(text),
        Some(News::Stage(stage)) => {
            if let (Stage::Download(done), Some(found)) = (stage, &updates.found) {
                updates.amount = updates.meter.text(done, found.release.size);
            }
            updates.state = State::Loading(stage);
        }
        Some(News::Done(Ok(()))) => {
            let args = std::env::args_os().skip(1).filter(|arg| arg != UPDATED);
            let next = Command::new(updates.dir.join(LAUNCHER))
                .args(args)
                .arg(UPDATED)
                .current_dir(&updates.dir)
                .spawn();
            match next {
                Ok(_) => {
                    exit.write(AppExit::Success);
                }
                Err(e) => {
                    updates.state = State::Failed(phrase!(
                        "Закройте лаунчер и откройте заново. {reason}",
                        reason = e
                    ));
                }
            }
        }
        Some(News::Done(Err(text))) => updates.state = State::Failed(text),
        None => {}
    }
    if updates.state == State::Ready
        && prefs.auto_update
        && !updates.tried
        && page != Page::Settings
    {
        updates.install();
    }
    let changed = before != mem::discriminant(&updates.state) || stage != phase(&updates.state);
    let moved = buttons != updates.buttons(page == Page::Home);
    if changed && lobby.launcher == Some(Title::Empire) && page != Page::Settings {
        // Кнопки сдвинулись: выбранной снова становится первая.
        if moved {
            lobby.selected = 0;
        }
        lobby.dirty = true;
    }
}

#[derive(Component)]
pub(super) struct Amount;

#[derive(Component)]
pub(super) struct Done;

/// Ход загрузки меняется часто, поэтому лаунчер ради него не перерисовывается.
pub(super) fn progress(
    lobby: Res<Lobby>,
    mut amount: Query<&mut Text, With<Amount>>,
    mut done: Query<&mut Node, With<Done>>,
) {
    let Some(updates) = &lobby.updates else {
        return;
    };
    let Some(part) = updates.progress() else {
        return;
    };
    for mut text in &mut amount {
        text.set_if_neq(Text(updates.text()));
    }
    for mut node in &mut done {
        let width = percent(part.clamp(0., 1.) * 100.);
        if node.width != width {
            node.width = width;
        }
    }
}

impl Layout<'_> {
    /// Уведомление на первой странице, под кнопкой «Играть».
    pub(super) fn update_notice(&mut self, p: &mut ChildSpawnerCommands, lobby: &Lobby) {
        let Some(updates) = lobby.updates.as_ref().filter(|u| u.is_notable()) else {
            return;
        };
        p.spawn((
            Node {
                width: percent(100),
                flex_direction: FlexDirection::Column,
                row_gap: px(9),
                padding: UiRect::axes(px(23), px(15)),
                border: UiRect::all(px(2)),
                border_radius: BorderRadius::all(px(10)),
                ..default()
            },
            BackgroundColor(PANEL),
            BorderColor::all(GOLD),
        ))
        .with_children(|p| self.update_state(p, updates, true));
    }

    fn update_state(&mut self, p: &mut ChildSpawnerCommands, updates: &Updates, home: bool) {
        p.spawn(label(updates.title(), &self.font, 22., GOLD));
        let failed = matches!(updates.state, State::Failed(_));
        let color = if failed { ALARM } else { IVORY };
        let text = updates.text();
        if !text.is_empty() {
            p.spawn((Amount, label(text, &self.font, 16., color)));
        }
        if let Some(done) = updates.progress() {
            p.spawn((
                Node {
                    width: percent(100),
                    height: px(12),
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(px(6)),
                    ..default()
                },
                BackgroundColor(INK),
                BorderColor::all(BRASS),
            ))
            .with_child((
                Done,
                Node {
                    width: percent(done * 100.),
                    height: percent(100),
                    border_radius: BorderRadius::all(px(6)),
                    ..default()
                },
                BackgroundColor(GOLD),
            ));
        }
        p.spawn(Node {
            column_gap: px(8),
            ..default()
        })
        .with_children(|p| {
            for (action, name, primary) in updates.buttons(home) {
                self.button(p, action, name, primary);
            }
        });
    }

    /// Страница «Обновления»: состояние и список изменений.
    pub(super) fn updates(&mut self, p: &mut ChildSpawnerCommands, lobby: &Lobby) {
        self.title(p, tr!("Обновления"));
        if let Some(updates) = &lobby.updates {
            self.update_state(p, updates, false);
        }
        let new = lobby.updates.as_ref().and_then(|u| u.found.as_ref());
        let (version, changes) = match new {
            Some(found) => (found.release.version, found.changes.clone()),
            None => own_changes(),
        };
        if !changes.is_empty() {
            let heading = tr!("Что нового в {version}", version = show_version(version));
            p.spawn(label(heading, &self.font, 20., GOLD));
        }
        for line in changes {
            p.spawn(label(
                format!("•  {}", di_lang::translated(&line)),
                &self.font,
                16.,
                IVORY,
            ));
        }
    }
}

/// Список изменений этой версии. Его же `tools/release.ps1` кладёт в выпуск.
fn own_changes() -> (update::Version, Vec<String>) {
    let text = include_str!("../../../../docs/Что нового.txt");
    update::parse_changes(text).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_are_written_for_this_version() {
        let (version, changes) = own_changes();
        assert_eq!(
            show_version(version),
            env!("CARGO_PKG_VERSION"),
            "обновите docs/Что нового.txt: первая строка — версия игры"
        );
        assert!(!changes.is_empty());
    }

    fn updates(state: State) -> Updates {
        // В этой папке игры нет, поэтому сеть не нужна.
        let mut updates = Updates::start(std::env::temp_dir().join("di-нет-такой-папки"));
        assert_eq!(updates.state, State::Off);
        updates.found = Some(Found {
            release: Release {
                version: [9, 0, 0, 0],
                size: 200,
                sha256: [0; 32],
            },
            changes: Vec::new(),
        });
        updates.state = state;
        updates
    }

    #[test]
    fn stopping_is_not_an_error() {
        let mut u = updates(State::Loading(Stage::Download(0)));
        u.begin(|_, desk| {
            while !open(desk).cancelled {
                thread::yield_now();
            }
            News::Done(Err(Key("Загрузка остановлена.").into()))
        });
        assert!(u.stop());
        u.thread.take().unwrap().join().unwrap();
        assert!(open(&u.desk).news.is_none());
        assert_eq!(u.state, State::Ready);
    }

    #[test]
    fn download_can_be_stopped_but_the_swap_cannot() {
        let mut u = updates(State::Loading(Stage::Download(50)));
        assert_eq!(u.progress(), Some(0.25));
        assert!(u.stop());
        assert!(open(&u.desk).cancelled);
        assert_eq!(u.state, State::Ready);
        u.state = State::Loading(Stage::Swap);
        open(&u.desk).swapping = true;
        assert!(!u.stop());
        assert_eq!(u.state, State::Loading(Stage::Swap));
    }
}

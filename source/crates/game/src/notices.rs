//! Лента сообщений под верхней строкой, как всплывающие строки исходной игры: банк, биржа, перевозки
//! и исследования своей компании, новости страны и отказы команд, которых не показало ни одно окно.

use bevy::prelude::*;
use di_core::economy::NewsItem;
use di_lang::{Lang, Phrase, phrase};

use crate::city::simulation::{ActionReply, Current};
use crate::hud::HEIGHT;
use crate::lines::{GREEN, PINK};
use crate::map::{MapView, panel::Panel};
use crate::person::Toast;
use crate::widgets::{GOLD, UiFont, card, card_node, text};
use crate::windows::{WindowSystems, Windows, rivalry};

/// Столько сообщений видно сразу: старые уступают место новым.
const SHOWN: usize = 4;
/// Сколько секунд сообщение на экране.
const LIFE: f32 = 8.0;

pub struct NoticesPlugin;

impl Plugin for NoticesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Feed>().add_systems(
            Update,
            (collect, draw)
                .chain()
                .after(WindowSystems)
                .after(crate::person::PersonSystems),
        );
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Notice {
    text: Phrase,
    color: Color,
}

#[derive(Resource, Default)]
struct Feed {
    /// Сообщение и время, когда оно погаснет.
    list: Vec<(Notice, f32)>,
}

impl Feed {
    fn push(&mut self, text: Phrase, color: Color, now: f32) {
        let notice = Notice { text, color };
        self.list.retain(|(n, _)| *n != notice);
        self.list.push((notice, now + LIFE));
        let extra = self.list.len().saturating_sub(SHOWN);
        self.list.drain(..extra);
    }
}

/// Что добавилось в конец списка, у которого лишнее убирают с начала.
fn fresh<'a, T: PartialEq>(old: &[T], new: &'a [T]) -> &'a [T] {
    let most = old.len().min(new.len());
    let same = (0..=most)
        .rev()
        .find(|&n| old[old.len() - n..] == new[..n])
        .unwrap_or(0);
    &new[same..]
}

/// Прошлые сообщения компании и новости страны.
type Seen = Option<(Vec<Phrase>, Vec<NewsItem>)>;

#[allow(clippy::too_many_arguments)]
fn collect(
    mut feed: ResMut<Feed>,
    mut seen: Local<Seen>,
    mut replies: MessageReader<ActionReply>,
    current: Res<Current>,
    time: Res<Time<Real>>,
    windows: Res<Windows>,
    (panel, map): (Res<Panel>, Res<MapView>),
    toast: Res<Toast>,
) {
    let now = time.elapsed_secs();
    let Some(snapshot) = &current.0 else {
        if seen.take().is_some() {
            feed.list.clear();
        }
        replies.clear();
        return;
    };
    for reply in replies.read() {
        let Err(e) = &reply.0 else { continue };
        let answer = Some(&reply.0);
        let told = windows.open.is_some() && windows.status.as_ref() == answer
            || windows.prospect.reply.as_ref() == answer
            || map.active && panel.status.as_ref() == answer
            || toast.message.as_ref().is_some_and(|(t, _)| t == e);
        if !told {
            feed.push(e.clone(), PINK, now);
        }
    }
    if !current.is_changed() {
        return;
    }
    let game = &snapshot.game;
    let (notices, news) = (&game.company().notices, &game.world.news.world);
    // о крупных событиях говорит карточка: второй раз в ленте они не нужны
    let told = |text: &Phrase| rivalry::told(game, text);
    if let Some((old, older)) = &mut *seen {
        if old != notices {
            for text in fresh(old, notices).iter().filter(|t| !told(t)) {
                feed.push(text.clone(), GREEN, now);
            }
            old.clone_from(notices);
        }
        if older != news {
            for item in fresh(older, news).iter().filter(|i| !told(&i.text)) {
                feed.push(phrase!("Новости: {text}", text = &item.text), GOLD, now);
            }
            older.clone_from(news);
        }
    } else {
        // партия только открылась: старое не повторяем
        *seen = Some((notices.clone(), news.clone()));
    }
}

#[derive(Component)]
struct Root;

fn draw(
    mut commands: Commands,
    mut feed: ResMut<Feed>,
    font: Option<Res<UiFont>>,
    time: Res<Time<Real>>,
    old: Query<Entity, With<Root>>,
    mut drawn: Local<(Vec<Notice>, Lang)>,
) {
    let now = time.elapsed_secs();
    if feed.list.iter().any(|(_, until)| *until <= now) {
        feed.list.retain(|(_, until)| *until > now);
    }
    let Some(font) = font else { return };
    let next: Vec<_> = feed.list.iter().map(|(n, _)| n.clone()).collect();
    let next = (next, di_lang::current());
    if *drawn == next {
        return;
    }
    for e in &old {
        commands.entity(e).despawn();
    }
    if !next.0.is_empty() {
        commands
            .spawn((
                Root,
                card(),
                // поверх окон: о долге или дивидендах игрок узнаёт сразу
                GlobalZIndex(28),
                Pickable::IGNORE,
                Node {
                    left: percent(50),
                    top: px(HEIGHT + 6.0),
                    padding: UiRect::axes(px(14), px(8)),
                    row_gap: px(4),
                    ..card_node()
                },
                UiTransform::from_translation(Val2::percent(-50.0, 0.0)),
            ))
            .with_children(|p| {
                for n in &next.0 {
                    // предел у строки, а не у рамки: иначе высота рамки считается без переноса
                    let line = Node {
                        max_width: px(528),
                        ..default()
                    };
                    p.spawn((text(&font.0, &n.text, 14., n.color), line));
                }
            });
    }
    *drawn = next;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_new_lines_are_announced() {
        assert_eq!(fresh(&[1, 2], &[1, 2, 3]), [3]);
        assert_eq!(fresh(&[1, 2, 3], &[2, 3, 4, 5]), [4, 5]);
        assert_eq!(fresh(&[1, 2], &[7, 8]), [7, 8]);
        assert!(fresh(&[1, 2], &[1, 2]).is_empty());
        assert!(fresh::<u8>(&[1], &[]).is_empty());
        assert_eq!(fresh(&[], &[1]), [1]);
    }

    #[test]
    fn repeated_and_old_lines_give_way() {
        let mut feed = Feed::default();
        for n in [0, 1, 2, 3, 4, 2] {
            feed.push(Phrase::raw(n.to_string()), GREEN, 0.0);
        }
        let texts: Vec<_> = feed.list.iter().map(|(n, _)| n.text.to_string()).collect();
        assert_eq!(texts, ["1", "3", "4", "2"]);
    }
}

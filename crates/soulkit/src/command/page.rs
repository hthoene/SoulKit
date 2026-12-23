//! Lists in pages.

use super::fault::Fault;
use crate::message::{Click, Message, Tone};

/// Lines on a page.
const LINES: usize = 8;

/// One page of a list with a line to turn the pages, or what is wrong with the number.
/// `command` shows the list again when `-p <page>` is added.
pub fn page<T>(
    title: Message,
    items: &[T],
    page: Option<usize>,
    command: &str,
    line: impl FnMut(&T) -> Message,
) -> Result<Vec<Message>, Fault> {
    page_turned(title, items, page, |to| format!("{command} -p {to}"), line)
}

/// The same for a command that takes the page in another way: `turn` answers with the whole line
/// that shows a page.
pub fn page_turned<T>(
    title: Message,
    items: &[T],
    page: Option<usize>,
    turn: impl Fn(usize) -> String,
    line: impl FnMut(&T) -> Message,
) -> Result<Vec<Message>, Fault> {
    let pages = items.len().div_ceil(LINES).max(1);
    let page = page.unwrap_or(1);
    let start = page.saturating_sub(1).saturating_mul(LINES);
    if page == 0 || page > pages {
        return Err(Fault::end(Message::new("common.last-page").arg(pages)));
    }
    let mut out = vec![title.heading()];
    out.extend(items.iter().skip(start).take(LINES).map(line));
    if pages > 1 {
        let arrow = |arrow: &str, to: usize| {
            let arrow = Message::text(arrow);
            if (1..=pages).contains(&to) {
                let click = Click::Run(turn(to));
                let explained = Message::new("common.show-page").arg(to);
                arrow.tone(Tone::Accent).click(click).hover(explained)
            } else {
                arrow.tone(Tone::Quiet)
            }
        };
        out.push(
            Message::new("common.page")
                .arg(arrow("«", page - 1))
                .arg(Message::from(page).tone(Tone::Value))
                .arg(Message::from(pages).tone(Tone::Value))
                .arg(arrow("»", page + 1))
                .tone(Tone::Label)
                .heading(),
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(count: usize, number: Option<usize>) -> Result<Vec<String>, Fault> {
        let items: Vec<usize> = (1..=count).collect();
        let lines = page("title".into(), &items, number, "/x", |&i| i.into())?;
        Ok(lines
            .iter()
            .map(|line| line.render(&|_| Some("%s%s/%s%s".to_owned())))
            .collect())
    }

    #[test]
    fn a_short_list_has_no_line_for_turning() {
        assert_eq!(shown(2, None).unwrap(), ["title", "1", "2"]);
        assert_eq!(shown(0, None).unwrap(), ["title"]);
        assert_eq!(shown(8, None).unwrap().len(), 9);
    }

    #[test]
    fn a_command_turns_its_pages_in_its_own_way() {
        let items = [0; 9];
        let turn = |to: usize| format!("/x {to} -a");
        let lines = page_turned("title".into(), &items, None, turn, |&i| i.into()).unwrap();
        let shown = format!("{:?}", lines.last().unwrap());
        assert!(shown.contains("Run(\"/x 2 -a\")"), "{shown}");
    }

    #[test]
    fn pages_hold_eight_lines_and_end() {
        let second = shown(17, Some(2)).unwrap();
        assert_eq!((second[1].as_str(), second[8].as_str()), ("9", "16"));
        assert_eq!(second[9], "«2/3»");
        assert_eq!(shown(17, Some(3)).unwrap().len(), 3);
        assert!(shown(17, Some(4)).is_err());
        assert!(shown(17, Some(usize::MAX)).is_err());
    }
}

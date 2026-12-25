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
    let title = title.heading();
    let title = if pages > 1 {
        let number = Message::new("common.page-of").arg(page).arg(pages);
        Message::dotted([title, number])
    } else {
        title
    };
    let mut out = vec![title];
    out.extend(items.iter().skip(start).take(LINES).map(line));
    let to = |key: &'static str, to: usize| {
        let explained = Message::new("common.show-page").arg(to);
        let turn = Message::new(key)
            .tone(Tone::Accent)
            .click(Click::Run(turn(to)));
        turn.hover(explained)
    };
    let before = (page > 1).then(|| to("common.previous-page", page - 1));
    let next = (page < pages).then(|| to("common.next-page", page + 1));
    if pages > 1 {
        let arrow = |arrow: &str| Message::text(arrow).tone(Tone::Line);
        let turns = Message::dotted(before.into_iter().chain(next));
        out.push(Message::join([arrow("‹ "), turns, arrow(" ›")]));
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
            .map(|line| line.render(&|key| crate::texts::own(key).map(str::to_owned)))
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
        assert_eq!(second[0], "title · page 2 of 3");
        assert_eq!(second[9], "‹ previous page · next page ›");
        let ends = [None, Some(3)].map(|page| shown(17, page).unwrap().pop());
        let ends = ends.each_ref().map(Option::as_deref);
        assert_eq!(ends, [Some("‹ next page ›"), Some("‹ previous page ›")]);
        assert_eq!(shown(17, Some(3)).unwrap().len(), 3);
        assert!(shown(17, Some(4)).is_err());
        assert!(shown(17, Some(usize::MAX)).is_err());
    }
}

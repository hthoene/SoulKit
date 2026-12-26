//! Tries the blocks that take and give files.

use super::super::{Export, FILES, Import, Incoming, MOST_PIECE, Outgoing};
use super::{Block, Data, Description, Fault, Found, PageText, Reason, Refused, Trial, Value};

impl Trial<'_> {
    /// All files of a page itself. Those of its objects are not tried.
    pub(super) fn files(&self, description: &Description, page: &str, text: &PageText) {
        let mut all = Vec::new();
        collect(&text.blocks, &mut all);
        if !all.is_empty() && !description.can.iter().any(|can| can == FILES) {
            self.fault(format!(
                "page {page}: it has files and does not say {FILES}"
            ));
        }
        for block in all {
            let tried = if block.is_import() {
                self.import(page, &block)
            } else {
                self.export(page, &block)
            };
            self.note(&format!("page {page}, {}", block.id()), tried);
        }
    }

    fn import(&self, page: &str, block: &Block) -> Found {
        if !(self.has("import") && self.has("do")) {
            return Err("it needs the functions import and do".to_owned());
        }
        let kinds: Vec<String> = block.get("kinds").unwrap_or_default();
        let kind = kinds.first().ok_or("it takes nothing")?;
        let most: u64 = block.get("most").unwrap_or(0);
        let begin = |id: &str, name: &str, bytes: u64| {
            Import::begin(id, Incoming::new(page, block.id(), name, bytes)).into_data()
        };
        let fine = format!("trial.{kind}");
        let id = self.id();
        for (what, request) in [
            ("another kind", begin(&id, "trial.no-such-kind", 1)),
            ("no kind", begin(&id, "trial", 1)),
            ("too long", begin(&id, &fine, most.saturating_add(1))),
            ("empty", begin(&id, &fine, 0)),
        ] {
            let refused = self.is_refused("import", &request, None);
            refused.map_err(|why| format!("a file that is {what}: {why}"))?;
        }
        let unknown = Import::piece(&*id, 0, vec![1]).into_data();
        let is_unknown = |what: &str| {
            let refused = self.is_refused("import", &unknown, Some(&Reason::NotFound));
            refused.map_err(|why| format!("a piece of a file that {what}: {why}"))
        };
        is_unknown("never began")?;
        let ask = |request: Import| self.reader().import(request).map_err(|why| why.to_string());
        // A name is only a text, whatever is in it.
        let file = Incoming::new(page, block.id(), format!("../../{fine}"), 1);
        for _ in 0..2 {
            let taken = ask(Import::begin(&*id, file.clone()))?;
            if taken.at != 0 {
                return Err(format!("nothing was sent, and it has {} bytes", taken.at));
            }
        }
        for _ in 0..2 {
            let taken = ask(Import::piece(&*id, 0, vec![1]))?;
            if taken.at != 1 {
                return Err(format!("one byte was sent, and it has {}", taken.at));
            }
        }
        let wrong = Import::end(&*id, "0".repeat(64)).into_data();
        let refused = self.is_refused("import", &wrong, None);
        refused.map_err(|why| format!("another checksum: {why}"))?;
        for _ in 0..2 {
            ask(Import::cancel(&*id))?;
        }
        is_unknown("was given up")
    }

    fn export(&self, page: &str, block: &Block) -> Found {
        if !self.has("export") {
            return Err("it needs the function export".to_owned());
        }
        let id = self.id();
        let ask = |request: Export| match self.reader().export(request) {
            // There may be nothing to give just now.
            Err(Fault::Refused(refused)) => Ok(Err(refused)),
            Err(why) => Err(why.to_string()),
            Ok(given) => Ok(Ok(given)),
        };
        let begun: Result<_, Refused> = ask(Export::begin(&*id, Outgoing::new(page, block.id())))?;
        if begun.is_err() {
            return Ok(());
        }
        let (mut at, mut waited) = (0, 0);
        loop {
            let Ok(given) = ask(Export::at(&*id, at))? else {
                return Ok(());
            };
            let Some(file) = given.file else {
                waited += 1;
                if waited > 1000 {
                    return Err("the file does not get ready".to_owned());
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
                continue;
            };
            let bytes = given.piece.map_or(0, |piece| piece.0.len());
            at += u64::try_from(bytes).unwrap_or(0);
            if at == file.bytes {
                break;
            }
            if bytes == 0 || bytes > MOST_PIECE || at > file.bytes {
                return Err(format!("a piece of {bytes} bytes, {at} of {}", file.bytes));
            }
        }
        ask(Export::cancel(&*id))?.map_err(|why| why.to_string())?;
        let gone: Data = Export::at(&*id, 0).into_data();
        self.is_refused("export", &gone, Some(&Reason::NotFound))
    }
}

fn collect(blocks: &[Block], all: &mut Vec<Block>) {
    for block in blocks {
        if block.is_import() || block.is_export() {
            all.push(block.clone());
        }
        collect(&block.blocks(), all);
    }
}

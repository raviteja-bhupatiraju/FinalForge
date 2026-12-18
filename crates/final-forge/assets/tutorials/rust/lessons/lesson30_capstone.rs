// Lesson 30: Capstone: a library inventory
//
// Time to put the pieces together.  This program manages a small lending
// library: books, members, loans, due dates and fines.  Nothing here is new;
// look for the lessons each part comes from:
//
//   newtypes and derives (10, 20)   BookId, MemberId, Day
//   enums with data and match (11)  Genre, Status, Event
//   traits and impl Trait (19)      Searchable, Display, FromStr
//   collections (16)                BTreeMap of books, HashMap of members
//   iterators and closures (17, 18) search, reports, statistics
//   error handling with ? (13, 14)  LibraryError, parsing a catalog
//   lifetimes (22)                  results that borrow from the library
//   testing (28)                    the tests at the bottom
//
// A design note worth copying: the Library owns ALL the data, and other
// things refer to books and members by ID (a small Copy value), not by
// reference.  That keeps the borrow checker happy and makes the state easy
// to save, print and test.  Rc<RefCell<..>> webs of objects are rarely
// needed in Rust.

use std::collections::{BTreeMap, HashMap};
use std::error::Error;
use std::fmt;
use std::str::FromStr;

// ---------------------------------------------------------------------------
// Small value types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BookId(u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MemberId(u32);

/// A date, counted in days since the library opened.  Plenty for a demo
/// and trivial to do arithmetic on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Day(u32);

impl fmt::Display for BookId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "B{:03}", self.0)
    }
}

impl fmt::Display for MemberId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "M{:02}", self.0)
    }
}

const LOAN_DAYS: u32 = 14;
const FINE_PER_DAY_CENTS: u32 = 25;
const MAX_FINE_CENTS: u32 = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Genre {
    Fiction,
    Science,
    History,
    Children,
}

impl FromStr for Genre {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "fiction" => Ok(Genre::Fiction),
            "science" => Ok(Genre::Science),
            "history" => Ok(Genre::History),
            "children" => Ok(Genre::Children),
            other => Err(format!("unknown genre {other:?}")),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Available,
    OnLoan { member: MemberId, due: Day },
    Lost,
}

#[derive(Debug, Clone)]
pub struct Book {
    id: BookId,
    title: String,
    author: String,
    year: u16,
    genre: Genre,
    status: Status,
}

#[derive(Debug, Clone)]
pub struct Member {
    id: MemberId,
    name: String,
    fines_cents: u32,
}

/// Everything that happened, for reports.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Lent { book: BookId, member: MemberId, day: Day },
    Returned { book: BookId, member: MemberId, day: Day, fine_cents: u32 },
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Debug, PartialEq)]
pub enum LibraryError {
    UnknownBook(BookId),
    UnknownMember(MemberId),
    NotAvailable(BookId),
    NotOnLoan(BookId),
    Parse { line: usize, reason: String },
}

impl fmt::Display for LibraryError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            LibraryError::UnknownBook(id) => write!(f, "no book {id}"),
            LibraryError::UnknownMember(id) => write!(f, "no member {id}"),
            LibraryError::NotAvailable(id) => write!(f, "book {id} is not available"),
            LibraryError::NotOnLoan(id) => write!(f, "book {id} is not on loan"),
            LibraryError::Parse { line, reason } => write!(f, "catalog line {line}: {reason}"),
        }
    }
}

// The std Error trait lets our error travel in a Box<dyn Error> alongside
// io errors and others.
impl Error for LibraryError {}

// ---------------------------------------------------------------------------
// A trait for searching
// ---------------------------------------------------------------------------

pub trait Searchable {
    /// The text a search looks at.
    fn haystack(&self) -> String;

    /// Case-insensitive "contains every word of the query".
    fn matches(&self, query: &str) -> bool {
        let hay = self.haystack().to_lowercase();
        query.split_whitespace().all(|w| hay.contains(&w.to_lowercase()))
    }
}

impl Searchable for Book {
    fn haystack(&self) -> String {
        format!("{} {} {}", self.title, self.author, self.year)
    }
}

impl Searchable for Member {
    fn haystack(&self) -> String {
        self.name.clone()
    }
}

impl fmt::Display for Book {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let status = match &self.status {
            Status::Available => "available".to_string(),
            Status::OnLoan { member, due } => format!("on loan to {member}, due day {}", due.0),
            Status::Lost => "lost".to_string(),
        };
        write!(f, "{} {:?} by {} ({}, {:?}) - {status}", self.id, self.title, self.author, self.year, self.genre)
    }
}

impl fmt::Display for Member {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} {} (fines {})", self.id, self.name, cents(self.fines_cents))
    }
}

// ---------------------------------------------------------------------------
// The library
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
pub struct Library {
    books: BTreeMap<BookId, Book>, // sorted by id: stable listings
    members: HashMap<MemberId, Member>,
    history: Vec<Event>,
    next_book: u32,
    next_member: u32,
}

impl Library {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_book(&mut self, title: &str, author: &str, year: u16, genre: Genre) -> BookId {
        self.next_book += 1;
        let id = BookId(self.next_book);
        let book = Book { id, title: title.into(), author: author.into(), year, genre, status: Status::Available };
        self.books.insert(id, book);
        id
    }

    pub fn add_member(&mut self, name: &str) -> MemberId {
        self.next_member += 1;
        let id = MemberId(self.next_member);
        self.members.insert(id, Member { id, name: name.into(), fines_cents: 0 });
        id
    }

    /// Builds a library from catalog text, one book per line:
    /// `title | author | year | genre`.  Blank lines and `#` comments are
    /// skipped.  The first bad line stops the import with an error that
    /// says where it is: `?` passes it straight up.
    pub fn from_catalog(text: &str) -> Result<Library, LibraryError> {
        let mut lib = Library::new();
        for (i, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (title, author, year, genre) = parse_catalog_line(line).map_err(|reason| LibraryError::Parse { line: i + 1, reason })?;
            lib.add_book(title, author, year, genre);
        }
        Ok(lib)
    }

    pub fn book(&self, id: BookId) -> Result<&Book, LibraryError> {
        self.books.get(&id).ok_or(LibraryError::UnknownBook(id))
    }

    /// Lends a book; returns the due date.
    pub fn lend(&mut self, book: BookId, member: MemberId, today: Day) -> Result<Day, LibraryError> {
        if !self.members.contains_key(&member) {
            return Err(LibraryError::UnknownMember(member));
        }
        let b = self.books.get_mut(&book).ok_or(LibraryError::UnknownBook(book))?;
        if b.status != Status::Available {
            return Err(LibraryError::NotAvailable(book));
        }
        let due = Day(today.0 + LOAN_DAYS);
        b.status = Status::OnLoan { member, due };
        self.history.push(Event::Lent { book, member, day: today });
        Ok(due)
    }

    /// Takes a book back; charges a fine if it is late.  Returns the fine.
    pub fn return_book(&mut self, book: BookId, today: Day) -> Result<u32, LibraryError> {
        let b = self.books.get_mut(&book).ok_or(LibraryError::UnknownBook(book))?;
        let Status::OnLoan { member, due } = b.status else {
            return Err(LibraryError::NotOnLoan(book));
        };
        b.status = Status::Available;
        let fine_cents = fine_for(today.0.saturating_sub(due.0));
        if let Some(m) = self.members.get_mut(&member) {
            m.fines_cents += fine_cents;
        }
        self.history.push(Event::Returned { book, member, day: today, fine_cents });
        Ok(fine_cents)
    }

    /// Books matching a query.  The iterator borrows the library (edition
    /// 2024 captures the lifetime of `self` and `query` automatically).
    pub fn search(&self, query: &str) -> impl Iterator<Item = &Book> {
        self.books.values().filter(move |b| b.matches(query))
    }

    /// Loans past their due date: (book, member, days late), most late first.
    pub fn overdue(&self, today: Day) -> Vec<(&Book, MemberId, u32)> {
        let mut late: Vec<_> = self
            .books
            .values()
            .filter_map(|b| match b.status {
                Status::OnLoan { member, due } if today > due => Some((b, member, today.0 - due.0)),
                _ => None,
            })
            .collect();
        late.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.id.cmp(&b.0.id)));
        late
    }

    /// Titles grouped by genre, each list sorted.
    pub fn titles_by_genre(&self) -> BTreeMap<Genre, Vec<&str>> {
        let mut map: BTreeMap<Genre, Vec<&str>> = BTreeMap::new();
        for b in self.books.values() {
            map.entry(b.genre).or_default().push(&b.title);
        }
        for titles in map.values_mut() {
            titles.sort();
        }
        map
    }

    /// Total fines owed, in cents.
    pub fn total_fines(&self) -> u32 {
        self.members.values().map(|m| m.fines_cents).sum()
    }

    pub fn mark_lost(&mut self, book: BookId) -> Result<(), LibraryError> {
        self.books.get_mut(&book).ok_or(LibraryError::UnknownBook(book))?.status = Status::Lost;
        Ok(())
    }
}

/// Splits one catalog line into its fields.  Errors are plain strings here;
/// `from_catalog` adds the line number.
fn parse_catalog_line(line: &str) -> Result<(&str, &str, u16, Genre), String> {
    let fields: Vec<&str> = line.split('|').map(str::trim).collect();
    let [title, author, year, genre] = fields[..] else {
        return Err(format!("expected 4 fields separated by |, found {}", fields.len()));
    };
    if title.is_empty() {
        return Err("empty title".into());
    }
    let year: u16 = year.parse().map_err(|_| format!("bad year {year:?}"))?;
    let genre: Genre = genre.parse()?;
    Ok((title, author, year, genre))
}

/// 25 cents per day late, at most $10.
fn fine_for(days_late: u32) -> u32 {
    (days_late * FINE_PER_DAY_CENTS).min(MAX_FINE_CENTS)
}

fn cents(c: u32) -> String {
    format!("${}.{:02}", c / 100, c % 100)
}

const CATALOG: &str = "\
# title | author | year | genre
The Hobbit | J. R. R. Tolkien | 1937 | fiction
A Brief History of Time | Stephen Hawking | 1988 | science
The Guns of August | Barbara Tuchman | 1962 | history
Where the Wild Things Are | Maurice Sendak | 1963 | children
The Silmarillion | J. R. R. Tolkien | 1977 | fiction
Cosmos | Carl Sagan | 1980 | science
";

// main returns a Result so `?` works here too; an Err would be printed and
// the program would exit with a failure code.
fn main() -> Result<(), Box<dyn Error>> {
    println!("== Loading the catalog ==");
    let mut lib = Library::from_catalog(CATALOG)?;
    for b in lib.books.values() {
        println!("  {b}");
    }
    let ada = lib.add_member("Ada Lovelace");
    let alan = lib.add_member("Alan Turing");

    println!("\n== Searching ==");
    for q in ["tolkien", "history", "sagan 1980"] {
        let hits: Vec<String> = lib.search(q).map(|b| b.title.clone()).collect();
        println!("  {q:?} -> {hits:?}");
    }
    let members_named_a: Vec<&str> = lib.members.values().filter(|m| m.matches("a")).map(|m| m.name.as_str()).collect();
    println!("  members matching \"a\": {}", members_named_a.len());

    println!("\n== Lending ==");
    let due = lib.lend(BookId(1), ada, Day(1))?;
    println!("  Ada borrows {} on day 1, due day {}", BookId(1), due.0);
    lib.lend(BookId(6), alan, Day(3))?;
    lib.lend(BookId(2), alan, Day(5))?;
    // Errors are values: report them and carry on.
    for (book, member) in [(BookId(1), alan), (BookId(99), alan), (BookId(3), MemberId(42))] {
        match lib.lend(book, member, Day(6)) {
            Ok(_) => println!("  lent {book}"),
            Err(e) => println!("  cannot lend: {e}"),
        }
    }

    println!("\n== Overdue on day 20 ==");
    for (book, member, days) in lib.overdue(Day(20)) {
        println!("  {} ({member}) is {days} day(s) late", book.title);
    }

    println!("\n== Returns ==");
    let fine = lib.return_book(BookId(1), Day(20))?;
    println!("  {} returned on day 20, fine {}", BookId(1), cents(fine));
    let fine = lib.return_book(BookId(2), Day(10))?;
    println!("  {} returned on day 10, fine {}", BookId(2), cents(fine));
    if let Err(e) = lib.return_book(BookId(3), Day(10)) {
        println!("  cannot return: {e}");
    }
    lib.mark_lost(BookId(4))?;
    println!("  total fines owed: {}", cents(lib.total_fines()));
    // HashMap order is arbitrary: sort by id for a stable listing.
    let mut members: Vec<&Member> = lib.members.values().collect();
    members.sort_by_key(|m| m.id);
    for m in members {
        println!("  {m}");
    }

    println!("\n== Report ==");
    for (genre, titles) in lib.titles_by_genre() {
        println!("  {genre:?}: {}", titles.join("; "));
    }
    let available = lib.books.values().filter(|b| b.status == Status::Available).count();
    let oldest = lib.books.values().min_by_key(|b| b.year).map(|b| b.title.as_str()).unwrap_or("-");
    println!("  {available} of {} books available; oldest: {oldest}", lib.books.len());
    println!("  history has {} events", lib.history.len());

    println!("\n== A broken catalog ==");
    match Library::from_catalog("Good | A | 2000 | fiction\nBad | B | soon | fiction") {
        Ok(_) => println!("  unexpectedly fine"),
        Err(e) => println!("  error: {e}"),
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Exercises
// ---------------------------------------------------------------------------
// These add methods to `Library` from a child module: a child module can
// see its parent's private fields, so `self.books` works here.
mod exercises {
    #![allow(dead_code, unused_variables)]
    use super::*;

    impl Library {
        // TODO 1: all authors, sorted, each once.
        // Hint: collect `b.author.as_str()` into a BTreeSet, then into a Vec.
        pub fn authors(&self) -> Vec<&str> {
            todo!("unique sorted authors")
        }

        // TODO 2: the titles currently on loan to `member`, sorted.
        // Hint: filter on `Status::OnLoan { member: m, .. } if m == member`
        // (use `matches!`), map to the title.
        pub fn loans_of(&self, member: MemberId) -> Vec<&str> {
            todo!("titles on loan to member")
        }

        // TODO 3: renew a loan: if the book is on loan and NOT overdue on
        // `today` (today <= due), set a new due date `today + LOAN_DAYS`
        // and return it.  Errors: UnknownBook, NotOnLoan, and NotAvailable
        // if it is overdue (overdue books cannot be renewed).
        // Hint: `get_mut`, `ok_or(...)?`, then match on the status.
        pub fn renew(&mut self, book: BookId, today: Day) -> Result<Day, LibraryError> {
            todo!("extend the due date")
        }

        // TODO 4: the most borrowed book according to `history` (count the
        // Event::Lent entries), with its count.  Ties go to the smaller
        // BookId.  None if nothing was ever lent.
        // Hint: count into a BTreeMap<BookId, usize>, then
        // `max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))`.
        pub fn most_borrowed(&self) -> Option<(BookId, usize)> {
            todo!("count Lent events")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (Library, MemberId, MemberId) {
        let mut lib = Library::from_catalog(CATALOG).expect("catalog parses");
        let a = lib.add_member("Ada");
        let b = lib.add_member("Bob");
        (lib, a, b)
    }

    #[test]
    fn catalog_loads_and_parses_errors_with_line_numbers() {
        let (lib, _, _) = sample();
        assert_eq!(lib.books.len(), 6);
        assert_eq!(lib.book(BookId(3)).unwrap().genre, Genre::History);
        let err = Library::from_catalog("\n\nX | Y | 1999 | poetry").unwrap_err();
        assert_eq!(err, LibraryError::Parse { line: 3, reason: "unknown genre \"poetry\"".into() });
        assert!(Library::from_catalog("only | three | fields").is_err());
    }

    #[test]
    fn lending_rules() {
        let (mut lib, a, b) = sample();
        assert_eq!(lib.lend(BookId(1), a, Day(0)), Ok(Day(14)));
        assert_eq!(lib.lend(BookId(1), b, Day(1)), Err(LibraryError::NotAvailable(BookId(1))));
        assert_eq!(lib.lend(BookId(77), b, Day(1)), Err(LibraryError::UnknownBook(BookId(77))));
        assert_eq!(lib.lend(BookId(2), MemberId(9), Day(1)), Err(LibraryError::UnknownMember(MemberId(9))));
    }

    #[test]
    fn fines_are_charged_and_capped() {
        let (mut lib, a, _) = sample();
        lib.lend(BookId(1), a, Day(0)).unwrap();
        assert_eq!(lib.return_book(BookId(1), Day(18)), Ok(100)); // 4 days late
        lib.lend(BookId(1), a, Day(20)).unwrap();
        assert_eq!(lib.return_book(BookId(1), Day(200)), Ok(MAX_FINE_CENTS));
        assert_eq!(lib.total_fines(), 1100);
        assert_eq!(lib.return_book(BookId(1), Day(201)), Err(LibraryError::NotOnLoan(BookId(1))));
        assert_eq!(cents(1100), "$11.00");
    }

    #[test]
    fn search_overdue_and_report() {
        let (mut lib, a, b) = sample();
        let tolkien: Vec<BookId> = lib.search("TOLKIEN").map(|bk| bk.id).collect();
        assert_eq!(tolkien, [BookId(1), BookId(5)]);
        lib.lend(BookId(2), a, Day(0)).unwrap();
        lib.lend(BookId(3), b, Day(5)).unwrap();
        let late: Vec<(BookId, u32)> = lib.overdue(Day(22)).iter().map(|(bk, _, d)| (bk.id, *d)).collect();
        assert_eq!(late, [(BookId(2), 8), (BookId(3), 3)]);
        assert_eq!(lib.titles_by_genre()[&Genre::Fiction], ["The Hobbit", "The Silmarillion"]);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_authors() {
        let (lib, _, _) = sample();
        let authors = lib.authors();
        assert_eq!(authors.len(), 5);
        assert_eq!(authors[0], "Barbara Tuchman");
        assert_eq!(authors.iter().filter(|a| a.contains("Tolkien")).count(), 1);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_loans_of() {
        let (mut lib, a, b) = sample();
        lib.lend(BookId(6), a, Day(0)).unwrap();
        lib.lend(BookId(1), a, Day(0)).unwrap();
        lib.lend(BookId(2), b, Day(0)).unwrap();
        assert_eq!(lib.loans_of(a), ["Cosmos", "The Hobbit"]);
        assert_eq!(lib.loans_of(MemberId(50)), Vec::<&str>::new());
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_renew() {
        let (mut lib, a, _) = sample();
        lib.lend(BookId(1), a, Day(0)).unwrap(); // due day 14
        assert_eq!(lib.renew(BookId(1), Day(10)), Ok(Day(24)));
        assert_eq!(lib.renew(BookId(1), Day(30)), Err(LibraryError::NotAvailable(BookId(1))));
        assert_eq!(lib.renew(BookId(2), Day(1)), Err(LibraryError::NotOnLoan(BookId(2))));
        assert_eq!(lib.renew(BookId(99), Day(1)), Err(LibraryError::UnknownBook(BookId(99))));
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_most_borrowed() {
        let (mut lib, a, b) = sample();
        assert_eq!(lib.most_borrowed(), None);
        for day in [0, 20] {
            lib.lend(BookId(3), a, Day(day)).unwrap();
            lib.return_book(BookId(3), Day(day + 1)).unwrap();
            lib.lend(BookId(2), b, Day(day)).unwrap();
            lib.return_book(BookId(2), Day(day + 1)).unwrap();
        }
        lib.lend(BookId(5), a, Day(40)).unwrap();
        assert_eq!(lib.most_borrowed(), Some((BookId(2), 2)));
    }
}

// Which page each row of a database CSV belongs to, and which of the page's lines repeat it.

use super::*;

const STANDUP: &str = "notion-import-2026-12-08/log/standup.md";
const STANDUP_2: &str = "notion-import-2026-12-08/log/standup-2.md";
const REVIEW: &str = "notion-import-2026-12-08/log/review.md";

impl Fixture {
    // Imports one database, "Log", from its CSV and its row pages (title, id, text).
    fn import_log(&mut self, csv: &str, pages: &[(&str, &str, &str)]) -> NotionImported {
        let mut entries = vec![(format!("Log {TASKS_ID}_all.csv"), csv)];
        for (title, id, text) in pages {
            entries.push((format!("Log/{}", md(title, id)), text));
        }
        let borrowed: Vec<(&str, &[u8])> = entries
            .iter()
            .map(|(name, text)| (name.as_str(), text.as_bytes()))
            .collect();
        let zip = self.zip("export.zip", &borrowed);
        self.import(&zip)
    }

    fn property(&self, page: &str, key: &str) -> Option<Value> {
        self.properties(page).get(key).cloned()
    }
}

// CHILD_ID sorts before HOME_ID, so its page comes first in file name order.
#[test]
fn same_titled_rows_keep_the_properties_of_their_own_page() {
    let mut f = fixture();
    let imported = f.import_log(
        "Name,Due,Owner\nStandup,\"December 1, 2026\",Ann\nStandup,\"December 2, 2026\",Bob\n",
        &[
            (
                "Standup",
                HOME_ID,
                "# Standup\n\nDue: December 1, 2026\nOwner: Ann\n\nAnn's notes.\n",
            ),
            (
                "Standup",
                CHILD_ID,
                "# Standup\n\nDue: December 2, 2026\nOwner: Bob\n\nBob's notes.\n",
            ),
        ],
    );

    assert_eq!((imported.pages, imported.left_out), (3, 0));
    for (page, person, due) in [
        (STANDUP, "Bob", "2026-12-02"),
        (STANDUP_2, "Ann", "2026-12-01"),
    ] {
        assert_eq!(f.body(page), format!("{person}'s notes.\n"));
        assert_eq!(f.property(page, "owner"), Some(value(person)));
        assert_eq!(f.property(page, "due"), Some(value(due)));
    }
}

#[test]
fn an_empty_row_does_not_take_the_page_of_a_filled_one() {
    let mut f = fixture();
    let imported = f.import_log(
        "Name,Due,Owner\nStandup,,\nStandup,\"December 2, 2026\",Bob\n",
        &[
            ("Standup", HOME_ID, "# Standup\n\nPlain notes.\n"),
            (
                "Standup",
                CHILD_ID,
                "# Standup\n\nDue: December 2, 2026\nOwner: Bob\n\nBob's notes.\n",
            ),
        ],
    );

    assert_eq!((imported.pages, imported.left_out), (3, 0));
    assert_eq!(f.body(STANDUP), "Bob's notes.\n");
    assert_eq!(f.property(STANDUP, "owner"), Some(value("Bob")));
    assert_eq!(f.body(STANDUP_2), "Plain notes.\n");
    assert_eq!(f.property(STANDUP_2, "owner"), None);
}

#[test]
fn same_titled_rows_with_the_same_values_still_make_one_page_each() {
    let mut f = fixture();
    let imported = f.import_log(
        "Name,Owner\nStandup,Ann\nStandup,Ann\n",
        &[
            ("Standup", HOME_ID, "# Standup\n\nOwner: Ann\n\nOne.\n"),
            ("Standup", CHILD_ID, "# Standup\n\nOwner: Ann\n\nTwo.\n"),
        ],
    );

    assert_eq!((imported.pages, imported.left_out), (3, 0));
    for (page, body) in [(STANDUP, "Two.\n"), (STANDUP_2, "One.\n")] {
        assert_eq!(f.property(page, "owner"), Some(value("Ann")));
        assert_eq!(f.body(page), body);
    }
}

#[test]
fn a_row_without_a_page_leaves_the_page_of_a_same_titled_row_alone() {
    let mut f = fixture();
    let imported = f.import_log(
        "Name,Owner\nStandup,Ann\nStandup,Bob\n",
        &[(
            "Standup",
            HOME_ID,
            "# Standup\n\nOwner: Bob\n\nBob's notes.\n",
        )],
    );

    assert_eq!((imported.pages, imported.left_out), (3, 0));
    assert_eq!(f.body(STANDUP), "Bob's notes.\n");
    assert_eq!(f.property(STANDUP, "owner"), Some(value("Bob")));
    assert_eq!(f.body(STANDUP_2), "");
    assert_eq!(f.property(STANDUP_2, "owner"), Some(value("Ann")));
}

#[test]
fn a_page_without_a_row_keeps_its_property_lines() {
    let mut f = fixture();
    let imported = f.import_log(
        "Name,Owner\nStandup,Ann\n",
        &[
            ("Standup", HOME_ID, "# Standup\n\nOwner: Ann\n\nOne.\n"),
            ("Standup", CHILD_ID, "# Standup\n\nOwner: Bob\n\nTwo.\n"),
        ],
    );

    assert_eq!(imported.pages, 3);
    assert_eq!(f.body(STANDUP), "Owner: Bob\n\nTwo.\n");
    assert_eq!(f.property(STANDUP, "owner"), None);
    assert_eq!(f.body(STANDUP_2), "One.\n");
    assert_eq!(f.property(STANDUP_2, "owner"), Some(value("Ann")));
}

// Review, the only row of its title, shows that pages write Project in another way.
#[test]
fn a_column_pages_write_differently_does_not_stop_a_match() {
    let mut f = fixture();
    let imported = f.import_log(
        "Name,Project,Owner\nReview,Site (a.md),Cy\nStandup,Site (a.md),Ann\nStandup,App (b.md),Bob\n",
        &[
            (
                "Review",
                ROW_ID,
                "# Review\n\nProject: Site (../a.md)\nOwner: Cy\n\nReviewed.\n",
            ),
            (
                "Standup",
                HOME_ID,
                "# Standup\n\nProject: Site (../a.md)\nOwner: Ann\n\nAnn's notes.\n",
            ),
            (
                "Standup",
                CHILD_ID,
                "# Standup\n\nProject: App (../b.md)\nOwner: Bob\n\nBob's notes.\n",
            ),
        ],
    );

    assert_eq!((imported.pages, imported.left_out), (4, 0));
    for (page, body, project) in [
        (REVIEW, "Reviewed.\n", "Site (a.md)"),
        (STANDUP, "Bob's notes.\n", "App (b.md)"),
        (STANDUP_2, "Ann's notes.\n", "Site (a.md)"),
    ] {
        assert_eq!(f.body(page), body);
        assert_eq!(f.property(page, "project"), Some(value(project)));
    }
}

// Project is written another way in the page, so neither row agrees with every line.
#[test]
fn the_row_agreeing_most_with_a_page_takes_it_from_an_earlier_row() {
    let mut f = fixture();
    f.import_log(
        "Name,Project,Owner\nStandup,Site (a.md),Ann\nStandup,App (b.md),Bob\n",
        &[(
            "Standup",
            HOME_ID,
            "# Standup\n\nProject: App (../b.md)\nOwner: Bob\n\nBob's notes.\n",
        )],
    );

    assert_eq!(f.body(STANDUP), "Bob's notes.\n");
    assert_eq!(f.property(STANDUP, "owner"), Some(value("Bob")));
    assert_eq!(f.property(STANDUP_2, "owner"), Some(value("Ann")));
}

// Links are written from each file's own folder, so a row and its page differ in them.
#[test]
fn a_row_with_more_links_than_another_keeps_its_own_page() {
    for (ann, bob) in [(HOME_ID, CHILD_ID), (CHILD_ID, HOME_ID)] {
        let mut f = fixture();
        f.import_log(
            "Name,Status,Project,Spec\n\
             Standup,Done,Site (Projects/Site.md),Plan (Docs/Plan.md)\n\
             Standup,Done,App (Projects/App.md),\n",
            &[
                (
                    "Standup",
                    ann,
                    "# Standup\n\nStatus: Done\nProject: Site (../Projects/Site.md)\nSpec: Plan (../Docs/Plan.md)\n\nAnn's notes.\n",
                ),
                (
                    "Standup",
                    bob,
                    "# Standup\n\nStatus: Done\nProject: App (../Projects/App.md)\n\nBob's notes.\n",
                ),
            ],
        );

        for page in [STANDUP, STANDUP_2] {
            let is_ann = f.body(page).contains("Ann's notes");
            let spec = f.property(page, "spec");
            assert_eq!(spec.is_some(), is_ann, "{page}: {spec:?}");
        }
    }
}

// The owner of the row each page's properties came from, found by the page's body.
fn assert_owners(f: &Fixture) {
    for page in [STANDUP, STANDUP_2] {
        let owner = match f.body(page).contains("Ann's notes") {
            true => "Ann",
            false => "Bob",
        };
        assert_eq!(f.property(page, "owner"), Some(value(owner)), "{page}");
    }
}

// No page writes a line for Button, and Zed's row has no page.
#[test]
fn a_row_without_a_page_does_not_take_one_for_having_fewer_columns() {
    let ann = "Standup,Done,Ann,made by a button";
    let zed = "Standup,Todo,Zed,";
    for rows in [[ann, zed], [zed, ann]] {
        let mut f = fixture();
        f.import_log(
            &format!("Name,Status,Owner,Button\n{}\n{}\n", rows[0], rows[1]),
            &[(
                "Standup",
                HOME_ID,
                "# Standup\n\nStatus: Done\nOwner: Ann\n\nAnn's notes.\n",
            )],
        );

        let page = [STANDUP, STANDUP_2]
            .into_iter()
            .find(|page| f.body(page).contains("Ann's notes"))
            .unwrap();
        assert_eq!(f.property(page, "owner"), Some(value("Ann")));
    }
}

// The second line of Notes is in the page too, before the columns that tell the rows apart.
#[test]
fn rows_with_two_line_values_starting_alike_keep_their_own_pages() {
    for (ann, bob) in [(HOME_ID, CHILD_ID), (CHILD_ID, HOME_ID)] {
        let mut f = fixture();
        f.import_log(
            "Name,Notes,Owner,Room\n\
             Standup,\"Agenda\nAnn two\",Ann,Blue\n\
             Standup,\"Agenda\nBob two\",Bob,\n",
            &[
                (
                    "Standup",
                    ann,
                    "# Standup\n\nNotes: Agenda\nAnn two\nOwner: Ann\nRoom: Blue\n\nAnn's notes.\n",
                ),
                (
                    "Standup",
                    bob,
                    "# Standup\n\nNotes: Agenda\nBob two\nOwner: Bob\n\nBob's notes.\n",
                ),
            ],
        );

        assert_owners(&f);
    }
}

#[test]
fn rows_differing_only_in_a_link_keep_their_own_pages() {
    for (ann, bob) in [(HOME_ID, CHILD_ID), (CHILD_ID, HOME_ID)] {
        let mut f = fixture();
        f.import_log(
            "Name,Project\n\
             Standup,Site (Projects/Site.md)\n\
             Standup,App (Projects/App.md)\n",
            &[
                (
                    "Standup",
                    ann,
                    "# Standup\n\nProject: Site (../Projects/Site.md)\n\nAnn's notes.\n",
                ),
                (
                    "Standup",
                    bob,
                    "# Standup\n\nProject: App (../Projects/App.md)\n\nBob's notes.\n",
                ),
            ],
        );

        for page in [STANDUP, STANDUP_2] {
            let project = match f.body(page).contains("Ann's notes") {
                true => "Site (Projects/Site.md)",
                false => "App (Projects/App.md)",
            };
            assert_eq!(f.property(page, "project"), Some(value(project)), "{page}");
        }
    }
}

// Zed's row has no page and looks most like Ann's, which Ann takes first.
#[test]
fn a_row_whose_best_page_is_taken_leaves_another_rows_page_alone() {
    let ann = "Standup,Done,Site (Docs/Site.md),";
    let bob = "Standup,,App (Docs/App.md),";
    let zed = "Standup,Done,Site (Docs/Site.md),Red";
    for (rows, ann_id, bob_id) in [
        ([ann, bob, zed], CHILD_ID, HOME_ID),
        ([zed, bob, ann], HOME_ID, CHILD_ID),
    ] {
        let mut f = fixture();
        f.import_log(
            &format!("Name,Status,Project,Room\n{}\n", rows.join("\n")),
            &[
                (
                    "Standup",
                    ann_id,
                    "# Standup\n\nStatus: Done\nProject: Site (../Docs/Site.md)\n\nAnn's notes.\n",
                ),
                (
                    "Standup",
                    bob_id,
                    "# Standup\n\nProject: App (../Docs/App.md)\n\nBob's notes.\n",
                ),
            ],
        );

        for page in [STANDUP, STANDUP_2] {
            let project = match f.body(page).contains("Ann's notes") {
                true => "Site (Docs/Site.md)",
                false => "App (Docs/App.md)",
            };
            assert_eq!(f.property(page, "project"), Some(value(project)), "{page}");
        }
    }
}

// Notion writes no line for an empty cell, nor for the title, so these are the page's own.
#[test]
fn a_first_line_like_a_property_the_row_hasnt_got_stays_in_the_page() {
    for line in [
        "Notes: remember the milk",
        "Notes:",
        "Name: the one I go by",
    ] {
        let mut f = fixture();
        f.import_log(
            "Name,Notes,Status\nTask,,\nOther,x,y\n",
            &[("Task", ROW_ID, &format!("# Task\n\n{line}\n\nMore.\n"))],
        );

        let page = format!("{IMPORT}/log/task.md");
        assert_eq!(f.property(&page, "notes"), None);
        assert_eq!(f.body(&page), format!("{line}\n\nMore.\n"));
    }
}

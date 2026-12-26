use super::*;

// The properties of the row titled "A" in a database exported as `csv`.
fn row_a(csv: &str) -> Mapping {
    let mut f = fixture();
    let zip = f.zip(
        "export.zip",
        &[(&format!("Sums {TASKS_ID}_all.csv"), csv.as_bytes())],
    );
    f.import(&zip);
    f.properties(&format!("{IMPORT}/sums/a.md"))
}

#[test]
fn a_column_a_number_would_lose_digits_of_stays_text() {
    let a = row_a(
        "Name,Phone,Account,Long\n\
         A,0812345678,12345678901234567.89,123456789012345678901\n\
         B,898765432,1.5,1\n",
    );
    assert_eq!(a.get("phone"), Some(&value("0812345678")));
    assert_eq!(a.get("account"), Some(&value("12345678901234567.89")));
    assert_eq!(a.get("long"), Some(&value("123456789012345678901")));
}

#[test]
fn a_column_of_plain_numbers_stays_numbers() {
    let a = row_a("Name,Whole,Part,Zeros\nA,0,0.5,2.50\nB,-12,-0.25,10\n");
    assert_eq!(a.get("whole"), Some(&Value::from(0)));
    assert_eq!(a.get("part"), Some(&Value::from(0.5)));
    assert_eq!(a.get("zeros"), Some(&Value::from(2.5)));
}

#[test]
fn a_page_titled_as_a_name_windows_reserves_is_imported_with_its_sub_pages() {
    for title in ["Con", "Aux", "COM1"] {
        let mut f = fixture();
        let zip = f.zip(
            "export.zip",
            &[
                (&md(title, HOME_ID), b"The page.\n"),
                (
                    &format!("{title} {HOME_ID}/{}", md("Child", CHILD_ID)),
                    b"Child text.\n",
                ),
            ],
        );
        let imported = f.import(&zip);

        assert_eq!((imported.pages, imported.left_out), (2, 0), "{title}");
        assert_eq!(f.paths().len(), 3, "{title}");
    }
}

use super::*;
use crate::{AccountKind, Entry, Statement, digest};

fn search(query: &str, lines: &[&str]) -> Vec<String> {
    let passages = lines
        .iter()
        .map(|line| Passage::new("test.pdf · PDF".into(), line.to_string()))
        .collect();
    rank(passages, query)
}

#[test]
fn totals_require_the_entire_concept_name_never_a_merchant_or_subphrase() {
    for c in CONCEPTS {
        for name in c.names {
            assert_eq!(concept(name).unwrap().names, c.names);
        }
        for alias in c.related {
            assert!(concept(alias).is_none(), "{alias}");
            assert!(c.matches(alias), "{alias}");
        }
    }
    for query in [
        "",
        "Grab",
        "GO-JEK",
        "Grab Food",
        "deliveroo",
        "NTUC FairPrice",
        "annual fee",
        "ride sharing excluding Grab",
        "food delivery and groceries",
        "sharing",
        "food",
    ] {
        assert!(concept(query).is_none(), "{query}");
    }
}

#[test]
fn ride_evidence_respects_boundaries_and_non_ride_services() {
    let rides = concept("  RiDe–SHARING  ").unwrap();
    for text in [
        "GRAB*SG",
        "Apple Pay GrabCar",
        "gojek singapore",
        "GO-JEK*123",
        "JustGrab",
        "CDG ZIG",
        "ComfortDelGro",
        "TADA",
        "UBER TRIP",
        "ride hailing",
        "rideshare",
    ] {
        assert!(rides.matches(text), "{text}");
    }
    let unrelated = [
        "GrabFood",
        "GRAB * FOOD SG",
        "Grab/GrabFood",
        "GrabMart",
        "Grab*Mart",
        "GRAB EXPRESS",
        "GrabPay",
        "Grab Pay",
        "GRAB top-up",
        "GrabUnlimited",
        "Uber*Eats",
        "GoJek GoFood",
        "Grab a coffee",
        "profit sharing",
        "park ride",
        "XGrab",
        "Gojek123",
        "égrab",
        "supergrabs",
        "tuberculosis",
        "Transport",
    ];
    for text in unrelated {
        assert!(!rides.matches(text), "{text}");
    }
    assert!(search("ride sharing", &unrelated).is_empty());
}

#[test]
fn specific_local_evidence_not_common_words_drives_expansion() {
    for (name, yes, no) in [
        ("food delivery", "GrabFood", "Grab ride"),
        ("meal delivery", "Grab * Food", "Food court"),
        ("food deliveries", "FoodPanda", "parcel delivery"),
        ("public transport", "BUS/MRT", "private transport"),
        ("public transit", "EZ-Link", "transit hotel"),
        ("public transport", "SimplyGo", "simply gojek"),
        ("groceries", "NTUC FairPrice", "NTUC Income"),
        ("supermarkets", "Sheng Siong", "Giant Ferris Wheel"),
        ("utilities", "GIRO SP Services", "SP power tools"),
        ("telecom", "Singtel", "M10"),
        ("subscriptions", "Spotify", "apple store"),
        ("online shopping", "Shopee", "shopping mall"),
        ("healthcare", "Raffles Medical", "raffles hotel"),
        ("salary", "GIRO SAL", "GIRO payment"),
        ("bank fees", "fall-below fee", "bank transfer"),
    ] {
        let c = concept(name).unwrap();
        assert!(c.matches(yes), "{yes}");
        assert!(!c.matches(no), "{no}");
        let hits = search(name, &[no, yes]);
        assert_eq!(hits.len(), 1, "{name}: {hits:?}");
        assert!(hits[0].contains("Related: ") && hits[0].ends_with(yes));
    }
}

#[test]
fn literal_then_all_keywords_then_related_with_stable_ties_and_a_cap() {
    let lines = [
        "GOJEK",
        "Grab",
        "Ryde",
        "ride-hailing",
        "sharing a ride",
        "See our new Ride Sharing rates and other terms",
        "sharing only",
    ];
    let hits = search("Ride Sharing", &lines);
    assert_eq!(hits, search("Ride Sharing", &lines));
    assert_eq!(hits.len(), 5);
    assert!(hits[0].ends_with(lines[5]));
    assert!(hits[1].ends_with(lines[4]));
    assert!(hits[..2].iter().all(|s| !s.contains("Related:")));
    assert!(
        hits[2..]
            .iter()
            .all(|s| s.contains("Related: ride sharing"))
    );
    assert!(hits[2].ends_with("ride-hailing"));
    assert!(hits[3].ends_with("GOJEK"));
    assert!(hits[4].ends_with("Grab"));

    let hits = search(
        "annual fee",
        &["service fee", "annual-fee", "Annual fee waived"],
    );
    assert!(hits[0].ends_with("Annual fee waived"));
    assert!(hits[1].ends_with("annual-fee"));
    assert!(hits[2].contains("Related: bank fees"));

    let hits = search("GOJEK", &["Grab", "SG GOJEK trip"]);
    assert_eq!(hits[0], "test.pdf · PDF\nSG GOJEK trip");
    assert!(hits[1].contains("Related: ride sharing"));
    assert!(search("bus", &["business", "airbus"]).is_empty());
    assert!(search("mystery charge", &["card charge"]).is_empty());
    assert_eq!(
        search("food delivery charges", &["delivery charges", "Deliveroo"]).len(),
        1
    );
}

#[cfg(feature = "pdf")]
fn document() -> Vec<u8> {
    use pdf_extract::{Document, Stream, dictionary};
    let mut doc = Document::new();
    let pages = doc.new_object_id();
    let font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
    });
    let text = b"BT /F1 12 Tf 40 750 Td (GOJEK SG) Tj 0 -22 Td (Grab Food) Tj ET";
    let contents = doc.add_object(Stream::new(dictionary! {}, text.to_vec()));
    let page = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages, "Contents" => contents,
        "MediaBox" => vec![0.into(), 0.into(), 600.into(), 800.into()],
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } }
    });
    doc.objects.insert(
        pages,
        dictionary! {
            "Type" => "Pages", "Count" => 1, "Kids" => vec![page.into()]
        }
        .into(),
    );
    let root = doc.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages});
    doc.trailer.set("Root", root);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    bytes
}

#[test]
fn statements_search_current_local_evidence_only() {
    let store = Store::open(":memory:").unwrap();
    #[cfg(feature = "pdf")]
    let bytes = document();
    #[cfg(not(feature = "pdf"))]
    let bytes = b"no PDF decoder".to_vec();
    let mut statement = Statement {
        id: digest(&bytes),
        filename: "sample.pdf".into(),
        bank: "DBS".into(),
        kind: AccountKind::Debit,
        currency: "SGD".into(),
        start: "2025-12-10".into(),
        end: "2026-01-09".into(),
        entries: vec![
            Entry::new("2026-01-01".into(), "GRAB SG".into(), -500),
            Entry::new("2026-01-02".into(), "GrabFood".into(), -400),
            Entry::new("2025-12-31".into(), "Ryde".into(), -300),
        ],
    };
    store.insert(&statement, &bytes).unwrap();
    let mut filter = Filter {
        merchant: "ride sharing".into(),
        month: "2026-01".into(),
        currency: "USD".into(),
        ..Filter::default()
    };
    assert!(statements(&store, &filter).unwrap().lines.is_empty());
    filter.currency = "SGD".into();
    let read = || statements(&store, &filter).unwrap().lines.join("\n");
    let hits = read();
    assert!(hits.contains("sample.pdf · Ledger · Related: ride sharing\n2026-01-01 · GRAB SG"));
    assert!(!hits.contains("Food") && !hits.contains("Ryde"));
    #[cfg(feature = "pdf")]
    assert!(hits.contains("sample.pdf · PDF · Related: ride sharing\nGOJEK SG"));
    #[cfg(not(feature = "pdf"))]
    assert!(hits.contains("Saved transactions were still searched"));
    statement.entries.remove(0);
    store.update(&statement).unwrap();
    assert!(!read().contains("Ledger"));
    store.remove(&statement.id).unwrap();
    assert!(read().is_empty());
}

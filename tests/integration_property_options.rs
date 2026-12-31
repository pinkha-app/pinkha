//! The options of a selection column and the order of the columns (#710),
//! through the façade.

use pinkha::ffi::PinkhaApi;
use serde_json::Value;
use uuid::Uuid;

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct Shelf {
    api: PinkhaApi,
    book: String,
    topics: String,
    mood: String,
}

fn column(
    api: &PinkhaApi,
    book: &str,
    name: &str,
    kind: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let id = Uuid::new_v4().to_string();
    api.add_property(
        book.into(),
        format!(r#"{{"id":"{id}","name":"{name}","type_":{kind}}}"#),
    )?;
    Ok(id)
}

fn shelf() -> Result<Shelf, Box<dyn std::error::Error>> {
    let path = std::env::temp_dir().join(format!("pinkha_options_{}.db", Uuid::new_v4()));
    let api = PinkhaApi::new(path.to_string_lossy().into_owned())?;
    let book = api.create_book("Journal".into())?;
    column(&api, &book, "Name", r#""Title""#)?;
    column(&api, &book, "__pinkha_page__", r#""Text""#)?;
    let topics = column(
        &api,
        &book,
        "Topics",
        r#"{"SelectionMultiple":["Time","Trust"]}"#,
    )?;
    let mood = column(&api, &book, "Mood", r#"{"Selection":["Calm","Bright"]}"#)?;
    for title in ["One", "Two"] {
        api.create_leaf_in_book(
            book.clone(),
            title.into(),
            format!(r#"{{"{topics}":{{"SelectionMultiple":["Trust","Time"]}},"{mood}":{{"Selection":"Calm"}}}}"#),
        )?;
    }
    Ok(Shelf {
        api,
        book,
        topics,
        mood,
    })
}

impl Shelf {
    fn json(&self) -> Result<Value, Box<dyn std::error::Error>> {
        Ok(serde_json::from_str(
            &self.api.get_book_json(self.book.clone())?,
        )?)
    }

    fn property(&self, id: &str) -> Result<Value, Box<dyn std::error::Error>> {
        let book = self.json()?;
        let properties = book["properties"].as_array().ok_or("no properties")?;
        Ok(properties
            .iter()
            .find(|p| p["id"] == id)
            .ok_or("no column")?
            .clone())
    }

    fn cells(&self, id: &str) -> Result<Vec<Value>, Box<dyn std::error::Error>> {
        let book = self.json()?;
        let entries = book["entries"].as_array().ok_or("no rows")?;
        Ok(entries.iter().map(|e| e["values"][id].clone()).collect())
    }

    fn names(&self) -> Result<Vec<String>, Box<dyn std::error::Error>> {
        let book = self.json()?;
        let properties = book["properties"].as_array().ok_or("no properties")?;
        Ok(properties
            .iter()
            .filter_map(|p| p["name"].as_str().map(str::to_string))
            .collect())
    }
}

#[test]
fn renaming_and_colouring_an_option_reaches_every_row() -> TestResult {
    let s = shelf()?;
    s.api.update_property_option(
        s.book.clone(),
        s.topics.clone(),
        "Trust".into(),
        " Faith ".into(),
        Some("purple".into()),
    )?;
    let topics = s.property(&s.topics)?;
    assert_eq!(
        topics["type_"]["SelectionMultiple"],
        serde_json::json!(["Time", "Faith"])
    );
    assert_eq!(
        topics["option_colors"],
        serde_json::json!({"Faith": "purple"})
    );
    for cell in s.cells(&s.topics)? {
        assert_eq!(
            cell["SelectionMultiple"],
            serde_json::json!(["Faith", "Time"])
        );
    }
    // The colour alone, then none again.
    s.api.update_property_option(
        s.book.clone(),
        s.mood.clone(),
        "Calm".into(),
        "Calm".into(),
        Some("blue".into()),
    )?;
    assert_eq!(s.property(&s.mood)?["option_colors"]["Calm"], "blue");
    s.api.update_property_option(
        s.book.clone(),
        s.mood.clone(),
        "Calm".into(),
        "Calm".into(),
        None,
    )?;
    assert!(s.property(&s.mood)?.get("option_colors").is_none());
    Ok(())
}

#[test]
fn a_name_already_taken_or_blank_and_an_unknown_colour_change_nothing() -> TestResult {
    let s = shelf()?;
    let before = s.json()?["properties"].clone();
    let rename = |name: &str, color: Option<&str>| {
        s.api.update_property_option(
            s.book.clone(),
            s.topics.clone(),
            "Trust".into(),
            name.into(),
            color.map(Into::into),
        )
    };
    assert!(rename("Time", None).is_err());
    assert!(rename("  ", None).is_err());
    assert!(rename("Trust", Some("mauve")).is_err());
    assert!(
        s.api
            .add_property_option(s.book.clone(), s.topics.clone(), "Time".into(), None)
            .is_err()
    );
    assert_eq!(s.json()?["properties"], before);
    Ok(())
}

#[test]
fn deleting_an_option_empties_the_cells_that_held_only_it() -> TestResult {
    let s = shelf()?;
    s.api
        .delete_property_option(s.book.clone(), s.mood.clone(), "Calm".into())?;
    s.api
        .delete_property_option(s.book.clone(), s.topics.clone(), "Time".into())?;
    assert_eq!(
        s.property(&s.mood)?["type_"]["Selection"],
        serde_json::json!(["Bright"])
    );
    assert_eq!(s.cells(&s.mood)?, ["Empty", "Empty"]);
    for cell in s.cells(&s.topics)? {
        assert_eq!(cell["SelectionMultiple"], serde_json::json!(["Trust"]));
    }
    Ok(())
}

#[test]
fn an_added_option_comes_last_with_its_colour() -> TestResult {
    let s = shelf()?;
    s.api.add_property_option(
        s.book.clone(),
        s.mood.clone(),
        "Still".into(),
        Some("green".into()),
    )?;
    let mood = s.property(&s.mood)?;
    assert_eq!(
        mood["type_"]["Selection"],
        serde_json::json!(["Calm", "Bright", "Still"])
    );
    assert_eq!(mood["option_colors"]["Still"], "green");
    Ok(())
}

#[test]
fn columns_take_the_order_given_and_the_hidden_one_stays() -> TestResult {
    let s = shelf()?;
    s.api
        .reorder_properties(s.book.clone(), vec![s.mood.clone(), s.topics.clone()])?;
    assert_eq!(s.names()?, ["Name", "__pinkha_page__", "Mood", "Topics"]);
    assert!(
        s.api
            .reorder_properties(s.book.clone(), vec![Uuid::new_v4().to_string()])
            .is_err()
    );
    Ok(())
}

#[test]
fn a_locked_book_keeps_its_options() -> TestResult {
    let s = shelf()?;
    s.api.update_book_locked(s.book.clone(), true)?;
    assert!(
        s.api
            .delete_property_option(s.book.clone(), s.mood.clone(), "Calm".into())
            .is_err()
    );
    assert_eq!(
        s.property(&s.mood)?["type_"]["Selection"],
        serde_json::json!(["Calm", "Bright"])
    );
    Ok(())
}

//! The options of a selection column: added, renamed, coloured and deleted
//! for the whole book, its rows and its filters included.

use std::collections::BTreeMap;

use uuid::Uuid;

use crate::application::error::PinkhaError;
use crate::application::unit_of_work::UnitOfWork;
use crate::domain::book::{Book, FilterCondition, OPTION_COLORS, Property, PropertyValue};

/// Adds an option at the end of the list.
pub fn add_option(
    uow: &dyn UnitOfWork,
    book_id: Uuid,
    property_id: Uuid,
    name: &str,
    color: Option<&str>,
) -> Result<(), PinkhaError> {
    change(uow, book_id, property_id, |property, _| {
        let name = free_name(property, name)?;
        paint(property, &name, color)?;
        options_of(property)?.push(name);
        Ok(())
    })
}

/// Renames an option wherever the book holds it, and gives it `color`
/// (`None`: no colour). The two are one gesture, so one write.
pub fn update_option(
    uow: &dyn UnitOfWork,
    book_id: Uuid,
    property_id: Uuid,
    option: &str,
    new_name: &str,
    color: Option<&str>,
) -> Result<(), PinkhaError> {
    change(uow, book_id, property_id, |property, uses| {
        let new_name = if new_name.trim() == option {
            option.to_string()
        } else {
            free_name(property, new_name)?
        };
        property.option_colors.remove(option);
        paint(property, &new_name, color)?;
        let options = options_of(property)?;
        match options.iter_mut().find(|o| *o == option) {
            Some(declared) => declared.clone_from(&new_name),
            // A value rows hold without the column declaring it.
            None => options.push(new_name.clone()),
        }
        uses.replace(option, Some(&new_name));
        Ok(())
    })
}

/// Deletes an option from the column and from every row that holds it.
pub fn delete_option(
    uow: &dyn UnitOfWork,
    book_id: Uuid,
    property_id: Uuid,
    option: &str,
) -> Result<(), PinkhaError> {
    change(uow, book_id, property_id, |property, uses| {
        options_of(property)?.retain(|o| o != option);
        property.option_colors.remove(option);
        uses.replace(option, None);
        Ok(())
    })
}

/// Gives colours to the options that have none, as an import brings them. A
/// colour chosen in Pinkha stays.
pub fn adopt_option_colors(
    uow: &dyn UnitOfWork,
    book_id: Uuid,
    property_id: Uuid,
    colors: BTreeMap<String, String>,
) -> Result<(), PinkhaError> {
    let mut book = uow.books().load(book_id)?;
    let property = find(&mut book, property_id)?;
    let before = property.option_colors.len();
    for (option, color) in colors {
        property.option_colors.entry(option).or_insert(color);
    }
    if property.option_colors.len() == before {
        return Ok(());
    }
    uow.books().save(&book)
}

/// Where a column's options are used: the cells and the filters.
struct Uses<'a> {
    book: &'a mut Book,
    property_id: Uuid,
}

impl Uses<'_> {
    /// Puts `new_name` in place of `option`, or takes `option` away.
    fn replace(&mut self, option: &str, new_name: Option<&str>) {
        for entry in &mut self.book.entries {
            if let Some(value) = entry.values.get_mut(&self.property_id) {
                replace_in(value, option, new_name);
            }
        }
        let property_id = self.property_id;
        for view in &mut self.book.views {
            view.filters.retain_mut(|filter| {
                if filter.property_id != property_id {
                    return true;
                }
                match &mut filter.condition {
                    FilterCondition::Equal(value) => {
                        replace_in(value, option, new_name);
                        *value != PropertyValue::Empty
                    }
                    FilterCondition::Contains(text) if text == option => match new_name {
                        Some(new_name) => {
                            *text = new_name.to_string();
                            true
                        }
                        None => false,
                    },
                    _ => true,
                }
            });
        }
    }
}

fn replace_in(value: &mut PropertyValue, option: &str, new_name: Option<&str>) {
    match value {
        PropertyValue::Selection(Some(held)) if held == option => match new_name {
            Some(new_name) => *held = new_name.to_string(),
            None => *value = PropertyValue::Empty,
        },
        PropertyValue::SelectionMultiple(held) if held.iter().any(|o| o == option) => {
            match new_name {
                Some(new_name) => {
                    for o in held.iter_mut().filter(|o| *o == option) {
                        *o = new_name.to_string();
                    }
                }
                None => held.retain(|o| o != option),
            }
            if held.is_empty() {
                *value = PropertyValue::Empty;
            }
        }
        _ => {}
    }
}

fn change(
    uow: &dyn UnitOfWork,
    book_id: Uuid,
    property_id: Uuid,
    edit: impl FnOnce(&mut Property, &mut Uses) -> Result<(), PinkhaError>,
) -> Result<(), PinkhaError> {
    let mut book = uow.books().load(book_id)?;
    if book.locked {
        return Err(PinkhaError::InvalidOperation("book is locked".to_string()));
    }
    let mut property = find(&mut book, property_id)?.clone();
    edit(
        &mut property,
        &mut Uses {
            book: &mut book,
            property_id,
        },
    )?;
    *find(&mut book, property_id)? = property;
    uow.books().save(&book)
}

fn find(book: &mut Book, property_id: Uuid) -> Result<&mut Property, PinkhaError> {
    book.properties
        .iter_mut()
        .find(|p| p.id == property_id)
        .ok_or(PinkhaError::NotFound(property_id))
}

fn options_of(property: &mut Property) -> Result<&mut Vec<String>, PinkhaError> {
    property
        .type_
        .options_mut()
        .ok_or_else(|| PinkhaError::InvalidOperation("the column has no options".to_string()))
}

/// `name` trimmed, refused when it is blank or another option's: two options
/// with one name could not be told apart again.
fn free_name(property: &mut Property, name: &str) -> Result<String, PinkhaError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(PinkhaError::InvalidOperation(
            "an option needs a name".to_string(),
        ));
    }
    if options_of(property)?.iter().any(|o| o == name) {
        return Err(PinkhaError::InvalidOperation(
            "another option has this name".to_string(),
        ));
    }
    Ok(name.to_string())
}

fn paint(property: &mut Property, option: &str, color: Option<&str>) -> Result<(), PinkhaError> {
    let Some(color) = color else { return Ok(()) };
    if !OPTION_COLORS.contains(&color) {
        return Err(PinkhaError::InvalidOperation(format!(
            "unknown colour: {color}"
        )));
    }
    property
        .option_colors
        .insert(option.to_string(), color.to_string());
    Ok(())
}

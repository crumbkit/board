use super::*;
use crate::tests::CONFIG;

#[test]
fn a_complete_config_parses() {
    let config = Config::parse(CONFIG).unwrap();
    assert_eq!(config.context.max_words, 10);
    assert_eq!(config.docs.directory, "docs");
    assert_eq!(config.plan.file, "PLAN.md");
}

#[test]
fn an_unknown_key_is_refused() {
    let text = CONFIG.replace("[expect]", "[expect]\nslack = 1");
    let error = Config::parse(&text).unwrap_err();
    assert_eq!(error.code(), "xtask::config::invalid");
}

#[test]
fn an_unknown_type_tag_is_refused() {
    let text = CONFIG.replace("board/lint-config/v1", "board/lint-config/v2");
    assert!(Config::parse(&text).is_err());
}

#[test]
fn a_missing_budget_is_refused() {
    let text = CONFIG.replace("[source]\nmax_lines = 3\n", "");
    assert!(Config::parse(&text).is_err());
}

#[test]
fn the_skills_and_mod_context_budgets_parse() {
    let config = Config::parse(CONFIG).unwrap();
    assert_eq!(config.skills.directory, "plugins");
    assert_eq!(config.skills.max_words, 10);
    assert_eq!(config.skills.max_description_words, 3);
    assert_eq!(config.mod_context.max_words, 400);
    assert_eq!(config.mod_context.per_item_words, 60);
}

#[test]
fn a_missing_mod_context_section_is_refused() {
    let start = CONFIG.find("[mod_context]").unwrap();
    let end = CONFIG.find("[source]").unwrap();
    let text = format!("{}{}", &CONFIG[..start], &CONFIG[end..]);
    let error = Config::parse(&text).unwrap_err();
    let ConfigError::Invalid { source } = &error else {
        panic!("{error}");
    };
    assert!(source.to_string().contains("mod_context"), "{source}");
}

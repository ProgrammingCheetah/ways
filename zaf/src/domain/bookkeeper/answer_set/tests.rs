use super::*;

/// D6's example set, as the design writes it.
const EXAMPLE: &str = r##"
[[entry]]
question = 1850
rule = "An unset [isolated] base is the checkout's origin/main, read as Option<RefName>."
per = ["#1644", "docs/zaf-actions.md §6.3"]

[[entry]]
question = 1851
escalate = "It changes the signed design's D9 (one launcher)."
recommend = "Keep D9: implement starts its programmer through zaf launch."
rests_on = [1849]

[[entry]]
question = 1852
rule = "A new task gives the gate its own environment; #1790 goes on as filed."
per = ["#1790"]
precedent = { question = 1799, quote = "a stored format is the Engineer's" }
replan = { epic = 1414, scope = "The gate runs with the [environment.gate] variables only." }
"##;

fn id(number: u64) -> TicketId {
    TicketId::from(number)
}

/// The refusals of `set`, each as `(question, why)`; panics when the set parses.
fn refusals(set: &str) -> Vec<(Option<u64>, String)> {
    match parse(set) {
        Ok(parsed) => panic!("the set parsed: {parsed:?}"),
        Err(refusals) => refusals
            .into_iter()
            .map(|refusal| {
                (
                    refusal.question.map(TicketId::get),
                    refusal.why.as_str().to_owned(),
                )
            })
            .collect(),
    }
}

/// Whether `set` is refused under `question` for a reason that holds `words`.
fn refused_for(set: &str, question: Option<u64>, words: &str) -> bool {
    refusals(set)
        .iter()
        .any(|(on, why)| *on == question && why.contains(words))
}

#[test]
fn answer_set_parses_the_designs_example() {
    let set = parse(EXAMPLE).expect("D6's example parses");
    assert_eq!(
        set.entries,
        vec![
            AnswerEntry::Rule {
                question: id(1850),
                text: RulingText::from(
                    "An unset [isolated] base is the checkout's origin/main, read as Option<RefName>."
                ),
                per: vec![
                    RulingSource::from("#1644"),
                    RulingSource::from("docs/zaf-actions.md §6.3"),
                ],
                precedent: None,
                rests_on: Vec::new(),
                replan: None,
            },
            AnswerEntry::Escalate {
                question: id(1851),
                reason: EscalationReason::from("It changes the signed design's D9 (one launcher)."),
                recommended: RulingText::from(
                    "Keep D9: implement starts its programmer through zaf launch."
                ),
                rests_on: vec![id(1849)],
            },
            AnswerEntry::Rule {
                question: id(1852),
                text: RulingText::from(
                    "A new task gives the gate its own environment; #1790 goes on as filed."
                ),
                per: vec![RulingSource::from("#1790")],
                precedent: Some(Precedent {
                    question: id(1799),
                    quote: Quote::from("a stored format is the Engineer's"),
                }),
                rests_on: Vec::new(),
                replan: Some(Replan {
                    epic: id(1414),
                    scope: ScopeLine::from(
                        "The gate runs with the [environment.gate] variables only."
                    ),
                }),
            },
        ]
    );
}

#[test]
fn answer_set_keeps_a_ruling_of_many_lines() {
    let set = parse("[[entry]]\nquestion = 7\nrule = \"\"\"Go on as filed.\nPer: #1644\"\"\"\n")
        .expect("a ruling may run over lines");
    let AnswerEntry::Rule { text, .. } = &set.entries[0] else {
        panic!("not a ruling: {set:?}");
    };
    assert_eq!(text.as_str(), "Go on as filed.\nPer: #1644");
}

#[test]
fn answer_set_refuses_rule_and_escalate_together() {
    let set = "[[entry]]\nquestion = 7\nrule = \"Go on.\"\nescalate = \"A door.\"\nrecommend = \"Go on.\"\n";
    assert!(refused_for(set, Some(7), "both rules and escalates"));
    let neither = "[[entry]]\nquestion = 8\nrests_on = [7]\n";
    assert!(refused_for(neither, Some(8), "neither rules nor escalates"));
}

#[test]
fn answer_set_refuses_an_unknown_field() {
    let in_entry = "[[entry]]\nquestion = 7\nrule = \"Go on.\"\nrest_on = [3]\n";
    assert!(refused_for(in_entry, Some(7), "an unknown field `rest_on`"));
    let at_top = "by = \"me\"\n[[entry]]\nquestion = 7\nrule = \"Go on.\"\n";
    assert!(refused_for(at_top, None, "an unknown field `by`"));
    let in_precedent = "[[entry]]\nquestion = 7\nrule = \"Go on.\"\n\
        precedent = { question = 3, quote = \"go on\", page = \"x\" }\n";
    assert!(refused_for(
        in_precedent,
        Some(7),
        "an unknown field `precedent.page`"
    ));
    let in_replan = "[[entry]]\nquestion = 7\nrule = \"Go on.\"\nreplan = { epic = 3, scope = \"x\", why = \"y\" }\n";
    assert!(refused_for(
        in_replan,
        Some(7),
        "an unknown field `replan.why`"
    ));
    let of_the_other_kind =
        "[[entry]]\nquestion = 7\nescalate = \"A door.\"\nrecommend = \"Go on.\"\nper = [\"#1\"]\n";
    assert!(refused_for(
        of_the_other_kind,
        Some(7),
        "`per` is not a field of an escalation"
    ));
    let recommend_on_a_ruling =
        "[[entry]]\nquestion = 7\nrule = \"Go on.\"\nrecommend = \"Go on.\"\n";
    assert!(refused_for(
        recommend_on_a_ruling,
        Some(7),
        "`recommend` is not a field of a ruling"
    ));
}

#[test]
fn answer_set_refuses_a_line_break_in_a_one_line_field() {
    let cases = [
        ("per", "rule = \"Go on.\"\nper = [\"#1\\n#2\"]"),
        (
            "escalate",
            "escalate = \"A\\ndoor.\"\nrecommend = \"Go on.\"",
        ),
        (
            "recommend",
            "escalate = \"A door.\"\nrecommend = \"Go\\r\\non.\"",
        ),
        (
            "replan.scope",
            "rule = \"Go on.\"\nreplan = { epic = 3, scope = \"one\\ntwo\" }",
        ),
        (
            "precedent.quote",
            "rule = \"Go on.\"\nprecedent = { question = 3, quote = \"go\\non\" }",
        ),
    ];
    for (field, body) in cases {
        let set = format!("[[entry]]\nquestion = 7\n{body}\n");
        assert!(
            refused_for(&set, Some(7), &format!("`{field}` holds a line break")),
            "{field}: {:?}",
            refusals(&set)
        );
    }
}

#[test]
fn answer_set_refuses_a_zaf_line_in_any_text() {
    let cases = [
        (
            "rule",
            "rule = \"\"\"Go on.\n  <!-- zaf:by bookkeeper -->\"\"\"",
        ),
        ("per", "rule = \"Go on.\"\nper = [\"<!-- zaf:ruling -->\"]"),
        (
            "escalate",
            "escalate = \"<!-- zaf:x -->\"\nrecommend = \"Go on.\"",
        ),
        (
            "recommend",
            "escalate = \"A door.\"\nrecommend = \"<!-- zaf:x -->\"",
        ),
        (
            "replan.scope",
            "rule = \"Go on.\"\nreplan = { epic = 3, scope = \"<!-- zaf:replan 9 -->\" }",
        ),
        (
            "precedent.quote",
            "rule = \"Go on.\"\nprecedent = { question = 3, quote = \"<!-- zaf:x -->\" }",
        ),
    ];
    for (field, body) in cases {
        let set = format!("[[entry]]\nquestion = 7\n{body}\n");
        assert!(
            refused_for(
                &set,
                Some(7),
                &format!("`{field}` holds a `<!-- zaf:` line")
            ),
            "{field}: {:?}",
            refusals(&set)
        );
    }
}

#[test]
fn answer_set_refuses_an_empty_text() {
    let cases = [
        ("rule", "rule = \"  \""),
        ("escalate", "escalate = \"\"\nrecommend = \"Go on.\""),
        ("recommend", "escalate = \"A door.\"\nrecommend = \"\""),
        // An empty scope would file `Re-plan scope: ` and read back as no re-plan at all.
        (
            "replan.scope",
            "rule = \"Go on.\"\nreplan = { epic = 3, scope = \" \" }",
        ),
        (
            "precedent.quote",
            "rule = \"Go on.\"\nprecedent = { question = 3, quote = \"\" }",
        ),
    ];
    for (field, body) in cases {
        let set = format!("[[entry]]\nquestion = 7\n{body}\n");
        assert!(
            refused_for(&set, Some(7), &format!("`{field}` is empty")),
            "{field}: {:?}",
            refusals(&set)
        );
    }
    let no_recommend = "[[entry]]\nquestion = 7\nescalate = \"A door.\"\n";
    assert!(refused_for(
        no_recommend,
        Some(7),
        "escalates with no `recommend`"
    ));
}

#[test]
fn answer_set_collects_every_refusal_naming_its_question_when_known() {
    let set = "[[entry]]\nquestion = 7\nrule = \"\"\nfoo = 1\n\
        [[entry]]\nrule = \"Go on.\"\n\
        [[entry]]\nquestion = \"eight\"\nrule = \"Go on.\"\n";
    let refused = refusals(set);
    assert!(refused.contains(&(Some(7), "an unknown field `foo`".to_owned())));
    assert!(refused.contains(&(Some(7), "`rule` is empty".to_owned())));
    assert!(refused.contains(&(None, "entry 2: names no `question`".to_owned())));
    assert!(refused.contains(&(
        None,
        "entry 3: `question` is not a ticket number".to_owned()
    )));
}

#[test]
fn answer_set_refuses_what_is_not_a_set() {
    assert!(refused_for("[[entry]\n", None, "the set is not TOML"));
    assert!(refused_for("", None, "the set holds no [[entry]]"));
    assert!(refused_for("entry = 3\n", None, "`entry` is not a list"));
    for (field, body) in [
        ("question", "question = 0\nrule = \"Go on.\""),
        (
            "rests_on",
            "question = 7\nrule = \"Go on.\"\nrests_on = [-2]",
        ),
    ] {
        let set = format!("[[entry]]\n{body}\n");
        assert!(
            refusals(&set)
                .iter()
                .any(|(_, why)| why.contains(&format!("`{field}` is not a ticket number"))),
            "{field}"
        );
    }
}

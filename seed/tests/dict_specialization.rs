mod common;

use common::{cinch_corpus, external_frontend, source_frontend};

#[test]
fn nested_instance_reaches_the_back_edge_of_a_long_cycle() {
    let source = cinch_corpus::source("dict_specialization", "cycle");
    let (code, _, ir) = source_frontend::run_project_with_ir(source).unwrap();
    assert_eq!(code, 42);
    if external_frontend::configured().unwrap().is_none() {
        return;
    }
    let names = [
        "alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta",
    ];
    for (name, next) in names.iter().zip(names.iter().cycle().skip(1)) {
        let marker = format!(".{name}$dict");
        let workers: Vec<_> = ir
            .split("\ndefine ")
            .filter(|definition| {
                definition
                    .lines()
                    .next()
                    .is_some_and(|line| line.contains(&marker))
            })
            .map(|definition| definition.split("\n}").next().unwrap())
            .collect();
        // Inspect both the entry wrapper and its private tail worker.
        let edge = format!(".{next}$dict");
        assert!(
            workers.iter().any(|body| body.contains(&edge)),
            "missing specialized edge from {name} to {next}"
        );
        for body in workers {
            assert!(!body.contains("@__apply"), "indirect dispatch in {body}");
        }
    }
}

fn assert_dict_kernel_inlined(ir: &str) {
    let kernel_bodies: Vec<_> = ir
        .split("\ndefine ")
        .filter(|definition| {
            definition
                .lines()
                .next()
                .is_some_and(|line| line.contains("dict$2dkernel") || line.contains("dict-kernel"))
        })
        .map(|definition| definition.split("\n}").next().unwrap())
        .collect();
    assert!(
        !kernel_bodies.is_empty(),
        "missing dict-kernel definition in emitted IR"
    );
    let forbidden = [
        "@__apply",
        ".mk(",
        ".dictionary(",
        "algebra$2fbits",
        "data$2fmachine",
        "Bits_Flags",
        "Eq_Flags",
        "Eq_Idx",
        "Ord_Idx",
        "mask$2deq",
        "mask-eq",
        "Eq_Tuple2",
        "Eq_Option",
    ];
    for body in kernel_bodies {
        for needle in forbidden {
            assert!(
                !body.contains(needle),
                "unexpected `{needle}` in inlined dict-kernel IR:\n{body}"
            );
        }
    }
}

#[test]
fn simple_dicts_and_bits_inline_without_dict_allocs() {
    let source = cinch_corpus::source("dict_specialization", "simple_dicts_inline");
    let (code, _, ir) = source_frontend::run_project_with_ir(source).unwrap();
    assert_eq!(code, 42);
    if external_frontend::configured().unwrap().is_none() {
        return;
    }
    assert_dict_kernel_inlined(&ir);
}

#[test]
fn cross_module_dicts_and_bits_inline_in_whole_scope() {
    let source = cinch_corpus::source("dict_specialization", "cross_module_dicts");
    let files = cinch_corpus::project_files("dict_specialization", source);
    let (code, _, ir) = source_frontend::run_project_ir_at_scope(&files, true).unwrap();
    assert_eq!(code, 42);
    if external_frontend::configured().unwrap().is_none() {
        return;
    }
    assert_dict_kernel_inlined(&ir);
}


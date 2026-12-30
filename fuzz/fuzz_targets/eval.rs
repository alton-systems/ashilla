// SPDX-License-Identifier: MPL-2.0

//! Any source read, compiled and run in a fresh package with small
//! budgets: it returns a value or an error, never panics, never reports
//! an internal error, never gives a rational that isn't in lowest
//! terms, never says that a value or a call was written where it wasn't, never goes
//! over its memory budget, never hands the host a copy larger than what was
//! left of it, never lets what a constructor made into another package, and
//! the engine keeps working afterwards.
//!
//! An input that is text is the source. One that isn't is a list of
//! choices for the generator of `tests/fuzz_smoke.rs`, which makes a few
//! chunks of it, mostly calls of the buffer functions: a byte changed in
//! source rarely leaves a valid edit.
//!
//! The package may read and edit one buffer, and open its own. They are
//! the host's, in memory, and no capability reaches a file, so nothing
//! an input does leaves the process. Whatever it did, the buffer is
//! sound: its history says how it got to its version, and no selection
//! is out of the text or inside a character.
//!
//! A fresh package per input: one shared between inputs keeps its
//! `state` across reloads, by design, so an input that fills it leaves
//! every later input out of memory.
#![no_main]

use ashilla::{Data, Effect, Error, Host, Limits, Package, check_selections};
use libfuzzer_sys::fuzz_target;

#[path = "../../tests/generate/mod.rs"]
mod generate;
use generate::{
    Gen, add_constructors, buffer_call, constructor_call, constructor_calls_are_right,
    copy_is_within_its_charge, form, made_values_stay_apart, numbers_are_reduced, places_are_right,
    shared,
};

const SETUP: &str = "(define buf (map-ref caps 'buffer)) (define own (map-ref caps 'own))";

const LIMITS: Limits = Limits {
    memory: 1 << 20,
    fuel: 100_000,
};

fn chunks(data: &[u8], buffer_functions: &[String]) -> Vec<String> {
    if let Ok(source) = std::str::from_utf8(data) {
        return vec![source.to_string()];
    }
    let mut g = Gen::Bytes(data);
    (0..1 + g.below(6))
        .map(|_| match g.below(13) {
            0..3 => form(&mut g, 4),
            3 => shared(&mut g),
            4 => constructor_call(&mut g, 3),
            _ => {
                let name = &buffer_functions[g.below(buffer_functions.len())];
                buffer_call(&mut g, name)
            }
        })
        .collect()
}

fuzz_target!(|data: &[u8]| {
    let host = Host::new(std::env::temp_dir());
    let id = host.new_buffer("é😀\r\nação\n\nlast");
    host.set_selections(id, vec![(0, 2), (11, 9)]).unwrap();
    let mut p = Package::load_granted(
        "fuzz",
        &[Effect::BufferEdit, Effect::BufferOpen],
        vec![("buffer", host.buffer_cap(id)), ("own", host.open_cap())],
        SETUP,
        &host,
        LIMITS,
    )
    .unwrap();
    add_constructors(&mut p);
    let mut names = p.base_names();
    names.retain(|n| n.starts_with("buffer-"));
    let chunks = chunks(data, &names);
    // One input's budget, however many chunks it is.
    p.set_fuel(LIMITS.fuel / chunks.len() as u64);
    let mut reader = Package::load("reader", &[], "", &host).unwrap();
    let mut sources = vec![SETUP.to_string()];
    for source in chunks {
        let result = p.run(&source);
        sources.push(source);
        constructor_calls_are_right(&p, result.as_ref().ok(), &sources);
        places_are_right(&p, result.as_ref().ok(), &sources, &mut reader);
        assert!(!matches!(result, Err(Error::Internal(_))), "{result:?}");
        if let Ok(value) = &result {
            assert!(numbers_are_reduced(value), "{value}");
            copy_is_within_its_charge(&p, value);
            made_values_stay_apart(value, &mut reader);
        }
        assert!(p.memory_used() <= LIMITS.memory);
        let (version, text) = host.buffer(id);
        assert_eq!(version as usize, host.history(id).len());
        assert_eq!(check_selections(&text, &host.selections(id)), Ok(()));
    }
    p.set_fuel(LIMITS.fuel);
    // A second chunk in the same package after the first one, whatever
    // it did (it may have redefined `+` in its module), then a reload,
    // which starts the module over.
    let after = p.run("(+ 1 1)");
    assert!(!matches!(after, Err(Error::Internal(_))), "{after:?}");
    assert!(p.memory_used() <= LIMITS.memory);
    if let Err(e) = p.reload("(define (two) (+ 1 1))") {
        assert_eq!(e, Error::OutOfMemory, "reload failed");
        return;
    }
    assert_eq!(p.call("two", &[]), Ok(Data::Int(2)));
});

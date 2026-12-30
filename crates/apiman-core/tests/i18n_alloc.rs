//! A lookup allocates no heap memory (SC-012).
//!
//! Keep only one test in this file, so that no other test allocates.

#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};

use apiman_core::i18n::{I18nCatalog, LocaleSource};

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

struct Counting;

// SAFETY: each method only counts and then calls the system allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::SeqCst);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::SeqCst);
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

struct Source;

impl LocaleSource for Source {
    fn load(&self, _: &str) -> Option<String> {
        Some("error.io: translated\n".to_owned())
    }
}

#[test]
fn lookups_do_not_allocate() {
    let catalog = I18nCatalog::with_locale("xx", &Source).unwrap();
    // The test harness can allocate on another thread. A lookup that allocates does so
    // in each attempt.
    let clean = (0..10).any(|_| {
        let before = ALLOCATIONS.load(Ordering::SeqCst);
        // A hit, an English fallback, and a missing key.
        for key in ["error.io", "error.write.conflict", "no.such.key"] {
            black_box(catalog.get(black_box(key)));
        }
        ALLOCATIONS.load(Ordering::SeqCst) == before
    });
    assert!(clean);
    assert!(ALLOCATIONS.load(Ordering::SeqCst) > 0);
    assert_eq!(catalog.get("error.io"), "translated");
}

// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Fontconfig substitutions for missing family names and ordinary text.

use super::{Config, FamilyId, Pattern, SystemFonts};
use alloc::borrow::ToOwned;
use core::ffi::CStr;
use std::ffi::CString;

#[cfg(feature = "fontconfig-dlopen")]
use fontconfig_sys::statics::LIB;
#[cfg(not(feature = "fontconfig-dlopen"))]
use fontconfig_sys::{FcDefaultSubstitute, FcPatternAddBool, FcPatternGetBool};
use fontconfig_sys::{
    FcMatchPattern, FcResultMatch,
    constants::{FC_COLOR, FC_FAMILY, FC_OUTLINE, FC_SCALABLE},
    ffi_dispatch,
};

impl SystemFonts {
    pub(crate) fn alias(&mut self, name: &str) -> Option<FamilyId> {
        if let Some(id) = self.aliases.get(name) {
            return *id;
        }
        let id = self.lookup_alias(name);
        // Both hits and misses come from arbitrary CSS. Bound their storage.
        if name.len() <= 256 {
            if self.aliases.len() >= 256 {
                self.aliases.clear();
            }
            self.aliases.insert(name.to_owned(), id);
        }
        id
    }

    fn lookup_alias(&self, name: &str) -> Option<FamilyId> {
        let config = self.config.as_ref()?;
        let mut pattern = Pattern::new()?;
        // Fontconfig appends its general fallback list even for a completely
        // unknown family. A second, empty family marks the end of substitutions
        // for this name. Never let a global default outrank the next CSS name.
        if name.is_empty()
            || !pattern.add_string(FC_FAMILY, &CString::new(name).ok()?)
            || !pattern.add_string(FC_FAMILY, c"")
        {
            return None;
        }
        let font = config.match_outline(&mut pattern, false)?;
        let matched = self
            .name_map
            .get(&font.get_string(FC_FAMILY, 0).ok()?)?
            .id();
        let mut found = false;
        for index in 0.. {
            let candidate = pattern.get_string(FC_FAMILY, index).ok()?;
            if candidate.is_empty() {
                return found.then_some(matched);
            }
            found |= self
                .name_map
                .get(&candidate)
                .is_some_and(|n| n.id() == matched);
        }
        None
    }
}

impl Config {
    pub(super) fn match_outline(&self, pattern: &mut Pattern, text: bool) -> Option<Pattern> {
        pattern.prefer(FC_SCALABLE, true);
        pattern.prefer(FC_OUTLINE, true);
        if text {
            pattern.prefer(FC_COLOR, false);
        }
        self.substitute(pattern, FcMatchPattern);
        // SAFETY: pattern owns a live, mutable FcPattern.
        unsafe {
            ffi_dispatch!(
                feature = "fontconfig-dlopen",
                LIB,
                FcDefaultSubstitute,
                pattern.inner.as_ptr()
            );
        }
        // These properties are preferences, not filters. Color fonts such as
        // COLRv1 can advertise both outline and scalable yet have empty base
        // paths. Only exclude those for implicit text, never an explicit alias.
        let usable = |font: &Pattern| {
            font.flag(FC_SCALABLE) && font.flag(FC_OUTLINE) && !(text && font.flag(FC_COLOR))
        };
        let best = self.font_match(pattern).ok()?;
        if usable(&best) {
            return Some(best);
        }
        // Keep duplicate coverage: a bitmap can cover exactly the same
        // characters as the outline face we need.
        let fonts = self.font_sort(pattern, false).ok()?;
        fonts
            .iter()
            .filter(|font| usable(font))
            .find_map(|font| self.font_render_prepare(pattern, &font))
    }
}

impl Pattern {
    fn prefer(&mut self, key: &CStr, value: bool) {
        // SAFETY: the pattern is live and key is NUL-terminated.
        unsafe {
            ffi_dispatch!(
                feature = "fontconfig-dlopen",
                LIB,
                FcPatternAddBool,
                self.inner.as_ptr(),
                key.as_ptr(),
                i32::from(value)
            );
        }
    }

    fn flag(&self, key: &CStr) -> bool {
        let mut value = 0;
        // SAFETY: the pattern is live; value is writable for this call.
        let result = unsafe {
            ffi_dispatch!(
                feature = "fontconfig-dlopen",
                LIB,
                FcPatternGetBool,
                self.inner.as_ptr(),
                key.as_ptr(),
                0,
                &raw mut value
            )
        };
        result == FcResultMatch && value == 1
    }
}

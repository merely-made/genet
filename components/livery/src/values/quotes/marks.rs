/// The outer and inner quotation marks of languages that don't use those of English, from the
/// Unicode Common Locale Data Repository, version 48.
pub(super) const BY_LANGUAGE: [([&str; 4], &str); 26] = [
    (["„", "”", "‚", "’"], "agq ff"),
    (
        ["«", "»", "‹", "›"],
        "am fa gsw jgo kkj mzn rm wae az-Cyrl fr-CH",
    ),
    (["”", "“", "’", "‘"], "ar syr ur"),
    (
        ["«", "»", "“", "”"],
        "ast blo bm br ca cv dyo el eu ewo ie it kab kk lij mg mua nnh pms sc sg ti es-US pt-AO pt-CH pt-CV pt-GQ pt-GW pt-LU pt-MO pt-MZ pt-PT pt-ST pt-TL",
    ),
    (["«", "»", "„", "“"], "bas be bua ky os ru sah tyv uk"),
    (["„", "“", "„", "“"], "bg lt prg"),
    (["„", "”", "‘", "’"], "bs"),
    (
        ["„", "“", "‚", "‘"],
        "cs de dsb et hr hsb is ksh lb luy mk nds sk sl bs-Cyrl",
    ),
    (["«", "»", "‘", "’"], "dua ksf nb nn no rw"),
    (["“", "”", "«", "»"], "eo"),
    (["“", "”", "‘", "’"], "ff-Adlm uz-AF uz-Arab uz-Cyrl"),
    (["”", "”", "’", "’"], "fi he lag rn se sn sv yi"),
    (["«", "»", "«", "»"], "fr hy oc yav"),
    (["«", "»", "”", "“"], "fr-CA"),
    (["‘", "’", "“", "”"], "fur ia tn ti-ER"),
    (["„", "”", "»", "«"], "hu szl"),
    (["「", "」", "『", "』"], "ja yue zh-HK zh-Hant zh-MO zh-TW"),
    (["„", "“", "«", "»"], "ka"),
    (["‘", "’", "‘", "’"], "nl"),
    (["„", "”", "«", "»"], "nmg pl ro"),
    (["«", "»", "„", "”"], "shi zgh"),
    (["„", "”", "’", "’"], "sr"),
    (["“", "’", "“", "”"], "st"),
    (["“", "”", "“", "”"], "tk"),
    (["»", "«", "›", "‹"], "ug kk-Arab kk-CN"),
    (["“", "”", "’", "‘"], "uz"),
];

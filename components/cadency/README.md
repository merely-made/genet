# cadency

CSS selector parsing and matching over any element tree.

Implement `Element` for your tree and `PseudoClass` for the dynamic states you
track, then `SelectorList::parse` and `matches`. The crate owns no DOM, no
atoms and no state vocabulary.

Covers type, universal, id, class and attribute selectors; the four
combinators; `:not()`, `:is()`, `:where()`, `:has()`; the nesting selector `&`; the structural family including
`:nth-child(an+b of S)`; and `:host`, `:host()`, `::slotted()`, `::part()`
across shadow-tree scopes. `parse_in` takes the prefixes that a style sheet
declared with `@namespace`. Quirks mode is not supported.

`::before` and `::after` (also `:before` / `:after`) use
`Selector::matches_generated` against the originating element; ordinary element
matching never selects them. The other pseudo-elements of the standards and every
`::-webkit-` name parse and match nothing, so they don't make a rule invalid.

Each parsed selector also reports what a cascade index needs: its specificity,
whether it reaches across a tree scope, the key its rightmost compound
requires, and whether it depends on siblings or on child-list structure.
`SelectorList::state_dependencies` says for each pseudo-class of yours whether a
change of it reaches the element, its descendants or its siblings, which is what
restyling after a hover needs.

The name is heraldry's: cadency marks tell which child of a house someone is,
by birth order and line of descent.

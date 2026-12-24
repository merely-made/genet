# filter-lists

Reads filter lists written in EasyList and uBlock syntax and checks a page's requests against
them. It is a `RequestFilter` for [`netfetcher`](../netfetcher/README.md). The matching itself is
done by [`adblock`](https://crates.io/crates/adblock), Brave's library.

The crate opens no file and no connection. The application brings the text of the lists and
decides which ones apply.

## Two kinds of lists

`Purpose` says what a list is for, and the two kinds are compiled apart:

| | `Content` | `Badware` |
| --- | --- | --- |
| Meant for | ads, trackers | sites that do harm |
| Checked for | what a page asks for | the same, and pages themselves |
| Turned off for a site | `leave_unfiltered` | never |
| Opened in spite of it | | `open_anyway`, for one host, until the application ends |

Because they are apart, an exception in an ad list can't let a harmful site through.

A rule that names no kind of request, such as `||example.com/get`, covers only what a page asks
for in a `Content` list. In a `Badware` list it covers pages too, and a line that is a whole
address counts from the start of the address. So a plain list of dangerous addresses works.

A page someone opens is not held back by an ad list, though tracking parameters come off its
address when a list says so (`$removeparam`). A request that names no visited page, or names its
own address as the page, such as a feed, is checked for harm only.

## Use

```rust
let (rules, facts) = Rules::compile(&lists);
let filter = Arc::new(ListFilter::default());
filter.replace_rules(rules);
context.filter = filter.clone();
```

- `Rules::compile` takes a while on long lists, so it belongs on a thread of its own.
  `replace_rules` then swaps the finished rules in.
- `await_rules`, called when an application starts, makes the first requests wait for
  `replace_rules`, 3 seconds at most. Without it they would go out unchecked.
- `ListFacts` tells a list's title, homepage and how long it lasts, how many rules were read,
  and how many weren't.
- `ListFilter::report(page)` lists what was blocked on a page, with the list and the rule.
  It starts over when the page is loaded again. The last 64 pages are held, and 200 different
  addresses for each. `counts(page)` gives only how many requests were made and how many were
  blocked. `changes()` goes up whenever something was blocked.
- `ListFilter::warning(page)` tells which rule blocks a page, for a warning. It never waits, so
  before the first rules have arrived it has nothing to say.

## What is read from a list

- **Rules about requests.** Rules that hide elements are counted and left out.
- **Hosts files and plain host names.** `0.0.0.0 ads.example` and `ads.example` both mean
  `||ads.example^`, as in uBlock.
- **Conditions.** `!#if`, `!#else` and `!#endif` are followed, with `&&`, `||`, `!` and
  brackets. `ext_ublock` and `cap_user_stylesheet` are true. The browser names, `adguard…` and
  the other known words are false. Lines under a condition with an unknown word are read.
- **Sublists.** `included` names the files a list wants inserted, `place_beside` gives their
  address when it is allowed (the list's own folder or below), and `including` inserts them.
- **`$redirect`** blocks the request, since no replacement files are shipped.

## Speed

`cargo test --release -p filter-lists --test speed -- --ignored --nocapture` prints a table. On a
4-core laptop from the fleet (2026-12-24), with made-up rules of mixed kinds:

| Rules | Compile | One request |
| ---: | ---: | ---: |
| 5,000 | 42 ms | 8 µs |
| 50,000 | 144 ms | 15 µs |
| 200,000 | 649 ms | 26 µs |

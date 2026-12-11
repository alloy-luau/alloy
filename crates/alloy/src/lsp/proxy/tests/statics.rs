//! Static members in the editor, under
//! `AlloyExperimentalStaticMembersAnalysis`: the member lists, the
//! hovers, and the quick fixes.

use super::super::hover::{static_function_hover, static_member_hover};
use super::super::*;

const WALLET: &str = concat!(
    "export struct Wallet\n",
    "    coins: number = 0\n",
    "    --- How many wallets exist.\n",
    "    static made: number = 0\n",
    "    static const MAX: number = 1000\n",
    "    private static registry: { Wallet } = {}\n",
    "end\n",
    "\n",
    "impl Wallet\n",
    "    static function create(coins: number): Wallet\n",
    "        Wallet.made += 1\n",
    "        return new Wallet { coins = coins }\n",
    "    end\n",
    "\n",
    "    function new(coins: number): Wallet\n",
    "        return Wallet.create(coins)\n",
    "    end\n",
    "\n",
    "    function balance(self): number\n",
    "        return self.coins\n",
    "    end\n",
    "\n",
    "    private static function clamp(n: number): number\n",
    "        return self.coins\n",
    "    end\n",
    "end\n",
    "\n",
    "const w = Wallet.new(5)\n",
    "print(w.coins, Wallet.made)\n",
);
const URI: &str = "file:///wallet.aly";
const MAIN: &str = "import { Wallet } from './wallet'\n\nconst a = Wallet.create(1)\nprint(a.coins, Wallet.made)\n";

/// The files with both flags on, in the project and in the editor.
fn flagged(sources: &[(&str, &str)], on: bool) -> State {
    let fflags = match on {
        true => alloy::fflags::FFlags::from_json(&json!({
            "AlloyExperimentalStaticMembersSyntax": "true",
            "AlloyExperimentalStaticMembersAnalysis": "true",
        })),

        false => alloy::fflags::FFlags::default(),
    };
    let mut st = State {
        root: Some(PathBuf::from("/")),
        mirror: PathBuf::from("/m"),
        snippets: true,
        fflags: fflags.clone(),
        ..State::default()
    };

    for (uri, src) in sources {
        let options = EmitOptions {
            file_name: uri.trim_start_matches("file://").to_string(),
            fflags: fflags.clone(),
            ..EmitOptions::default()
        };
        st.docs.insert(
            (*uri).to_string(),
            Doc::new(
                (*src).to_string(),
                1,
                &options,
                &alloy::luaux::Config::default(),
                None,
            ),
        );
    }

    st
}

/// The line and the column right after the first `needle` of a source.
fn after(src: &str, needle: &str) -> (u32, u32) {
    position_of(src, src.find(needle).expect(needle) + needle.len())
}

/// What the child lists on the class table: each member, on the type
/// and on a value alike.
fn child_list() -> Value {
    json!([
        { "label": "coins", "kind": 5 },
        { "label": "made", "kind": 5 },
        { "label": "MAX", "kind": 5 },
        { "label": "registry", "kind": 5 },
        { "label": "create", "kind": 3 },
        { "label": "new", "kind": 3 },
        { "label": "balance", "kind": 3 },
        { "label": "clamp", "kind": 3 },
    ])
}

fn labels(result: &Value) -> Vec<String> {
    result
        .as_array()
        .into_iter()
        .flatten()
        .map(|i| format!("{}:{}", i["label"].as_str().unwrap_or(""), i["kind"]))
        .collect()
}

/// After the type the list holds the statics, and after a value the
/// members of the value. A private static stays inside the `impl`.
#[test]
fn the_type_and_its_values_list_their_own_members() {
    let st = flagged(&[(URI, WALLET), ("file:///main.aly", MAIN)], true);
    let split = |uri: &str, src: &str, needle: &str| {
        let (line, character) = after(src, needle);
        let mut result = child_list();
        st.split_statics(uri, line, character, &mut result);

        labels(&result)
    };

    // Outside the `impl`: the public statics, a field and a constant by
    // their kinds, and the functions that take no `self`.
    assert_eq!(
        split(URI, WALLET, "print(w.coins, Wallet."),
        ["coins:5", "made:5", "MAX:21", "create:3", "new:3"]
    );
    assert_eq!(
        split("file:///main.aly", MAIN, "print(a.coins, Wallet."),
        ["coins:5", "made:5", "MAX:21", "create:3", "new:3"]
    );
    // Inside it the private ones too.
    assert_eq!(
        split(URI, WALLET, "        Wallet."),
        [
            "coins:5",
            "made:5",
            "MAX:21",
            "registry:5",
            "create:3",
            "new:3",
            "clamp:3"
        ]
    );
    // A value, by its name and as `self`, in each file.
    assert_eq!(split(URI, WALLET, "print(w."), ["coins:5", "balance:3"]);
    assert_eq!(split(URI, WALLET, "return self."), ["coins:5", "balance:3"]);
    assert_eq!(
        split("file:///main.aly", MAIN, "print(a."),
        ["coins:5", "balance:3"]
    );

    // With the flag off the list stays as the child wrote it.
    let off = flagged(&[(URI, WALLET)], false);
    let (line, character) = after(WALLET, "print(w.");
    let mut result = child_list();
    off.split_statics(URI, line, character, &mut result);
    assert_eq!(result, child_list());
}

/// A `static function` has no `self`, so the list after the word there
/// takes no method from the `impl`.
#[test]
fn a_static_function_reads_no_member_through_self() {
    let st = flagged(&[(URI, WALLET)], true);
    let members = |needle: &str| {
        let at = WALLET.rfind(needle).expect(needle) + needle.len();
        let (line, character) = position_of(WALLET, at);

        st.impl_self_members(URI, line, character, &json!([])).len()
    };

    // The last `self.` stands in `clamp`, the first one in `balance`.
    assert_eq!(members("return self."), 0);

    let (line, character) = after(WALLET, "return self.");
    assert_eq!(
        st.impl_self_members(URI, line, character, &json!([])).len(),
        1
    );
}

/// A static says what it is where the struct declares it and where
/// code reads it, in the file and through an import.
#[test]
fn a_static_hovers_as_the_struct_writes_it() {
    let st = flagged(&[(URI, WALLET), ("file:///main.aly", MAIN)], true);
    let hover = |uri: &str, src: &str, needle: &str, word: &str| {
        let start = src.find(needle).expect(needle) + needle.find(word).expect(word);

        static_member_hover(&st, &st.docs[uri], start, start + word.len())
    };
    let made = "```alloy\nstatic made: number\n```\nA static of `struct Wallet`.\n\n---\n\nHow many wallets exist.";

    assert_eq!(
        hover(URI, WALLET, "static made: number", "made").as_deref(),
        Some(made)
    );
    assert_eq!(
        hover(URI, WALLET, "Wallet.made += 1", "made").as_deref(),
        Some(made)
    );
    // The doc comment comes from the sources of the imports, which a
    // state built by hand does not load.
    assert_eq!(
        hover("file:///main.aly", MAIN, "Wallet.made", "made").as_deref(),
        Some("```alloy\nstatic made: number\n```\nA static of `struct Wallet`.")
    );
    assert_eq!(
        hover(URI, WALLET, "static const MAX", "MAX").as_deref(),
        Some("```alloy\nstatic const MAX: number = 1000\n```\nA static of `struct Wallet`.")
    );
    assert_eq!(
        hover(URI, WALLET, "static registry", "registry").as_deref(),
        Some("```alloy\nprivate static registry: { Wallet }\n```\nA static of `struct Wallet`.")
    );
    // A field of a value is no static.
    assert_eq!(hover(URI, WALLET, "print(w.coins", "coins"), None);
}

/// A function of the type says `static`, with the word and as `new`
/// without it. A method keeps its own shape.
#[test]
fn a_function_of_the_type_hovers_as_a_static() {
    let st = flagged(&[(URI, WALLET), ("file:///main.aly", MAIN)], true);
    let child = |head: &str| format!("```luau\n{head}\n```");
    let hover = |uri: &str, head: &str| static_function_hover(&child(head), &st, &st.docs[uri]);

    assert_eq!(
        hover(URI, "function Wallet.create(coins: number): Wallet").as_deref(),
        Some("```alloy\nstatic function Wallet.create(coins: number): Wallet\n```")
    );
    assert_eq!(
        hover(
            "file:///main.aly",
            "function Wallet.new(coins: number): Wallet"
        )
        .as_deref(),
        Some("```alloy\nstatic function Wallet.new(coins: number): Wallet\n```")
    );
    assert_eq!(
        hover(URI, "function Wallet.balance(self: Wallet): number"),
        None
    );

    // The child's doc comment goes under a rule.
    let with_doc = format!(
        "{}\n\n----------\nMakes a wallet.",
        child("function Wallet.create(coins: number): Wallet")
    );
    assert_eq!(
        static_function_hover(&with_doc, &st, &st.docs[URI]).as_deref(),
        Some(
            "```alloy\nstatic function Wallet.create(coins: number): Wallet\n```\n\n---\n\nMakes a wallet."
        )
    );
}

/// The report that asks for the word carries the fix that writes it,
/// and a read of a static through `self` carries the rewrite.
#[test]
fn the_reports_carry_their_quick_fixes() {
    let src = concat!(
        "struct Wallet\n",
        "    coins: number = 0\n",
        "    static made: number = 0\n",
        "end\n",
        "\n",
        "impl Wallet\n",
        "    private function zero(): Wallet\n",
        "        return new Wallet {}\n",
        "    end\n",
        "\n",
        "    function count(self): number\n",
        "        return self.made\n",
        "    end\n",
        "end\n",
    );
    let st = flagged(&[(URI, src)], true);
    let actions = st.compiler_actions(URI, ((0, 0), (99, 0)));
    let found: Vec<(&str, &Value)> = actions
        .iter()
        .map(|a| {
            (
                a["title"].as_str().unwrap_or(""),
                &a["edit"]["changes"][URI],
            )
        })
        .collect();

    assert_eq!(found.len(), 2, "{actions:?}");
    assert_eq!(found[0].0, "Add `static`");
    assert_eq!(
        *found[0].1,
        json!([{
            "range": { "start": { "line": 6, "character": 12 }, "end": { "line": 6, "character": 12 } },
            "newText": "static ",
        }])
    );
    assert_eq!(found[1].0, "Rewrite as `Wallet.made`");
    assert_eq!(
        *found[1].1,
        json!([{
            "range": { "start": { "line": 11, "character": 15 }, "end": { "line": 11, "character": 24 } },
            "newText": "Wallet.made",
        }])
    );
}

const DIRECTLY: &str = "an App renders at once; set the state directly";
const CLASS: &str = "write a function component with useState and useEffect";
const LOADED: &str = "import the file directly; useQuery gives undefined while its rows load";
const TREE: &str =
    "write the elements as TSX, and pass a component or data instead of finished elements";

const LACKING: [(&[&str], &str); 13] = [
    (
        &["createPortal"],
        "use <dialog> with showModal(), or position: fixed",
    ),
    (
        &["useTransition", "startTransition", "useDeferredValue"],
        DIRECTLY,
    ),
    (&["Component", "PureComponent"], CLASS),
    (&["Suspense", "lazy"], LOADED),
    (
        &[
            "createElement",
            "cloneElement",
            "Children",
            "isValidElement",
        ],
        TREE,
    ),
    (&["createRef"], "use useRef(null)"),
    (
        &["useSyncExternalStore"],
        "use useState, or useQuery for data of the App",
    ),
    (
        &["useActionState", "useOptimistic", "useFormStatus"],
        "keep the state with useState and await the function of useAction",
    ),
    (
        &["useInsertionEffect"],
        "put the CSS in a .css file and import it",
    ),
    (
        &["useEffectEvent"],
        "keep the function in a ref and call ref.current()",
    ),
    (
        &["StrictMode", "Profiler", "useDebugValue", "act"],
        "leave it out",
    ),
    (
        &["ViewTransition", "addTransitionType", "Activity"],
        "use transition, @keyframes or the prop hidden",
    ),
    (
        &["cache", "cacheSignal", "captureOwnerStack"],
        "use useMemo, or useQuery for data of the App",
    ),
];

pub fn instead(name: &str) -> String {
    LACKING
        .iter()
        .find(|(names, _)| names.contains(&name))
        .map_or_else(
            || format!("for a type write import type {{ {name} }}"),
            |(_, hint)| (*hint).to_owned(),
        )
}

pub fn is_react(specifier: &str) -> bool {
    matches!(specifier.split('/').next(), Some("react" | "react-dom"))
}

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CORES = {
    "liquid-core": ROOT / "liquid/liquid-core/src",
    "meta-harness-core": ROOT / "meta-harness/meta-harness-core/src",
}
SETTINGS = ROOT / "liquid/app/flutter_rust_bridge.yaml"
INPUT = re.compile(r"^rust_input: (.*)$", re.M)
PLACE = re.compile(r"(?<=[\w>)])\s+=>?\s.*?,$(?=\n(?:\s*(?:#\[|pub )|\s*\Z))", re.M | re.S)
SHARED = {"String", "Option", "Vec", "bool", "f64", "u8", "u16", "u32", "u64", "i64"}
SHOWN = {"ShownLines", "ShownName", "ShownText"}
IDENTITIES = {
    "AreaId", "AutomationId", "BlockId", "FieldId", "FolderId", "OptionId", "PageId", "RowId",
}
PLAIN = {
    "names a thing for T3 or Git, which get it back unchanged": """
        AccountCandidate.account AccountCandidate.name AccountOverride.account AccountOverride.name
        AccountProject.inherited AccountProject.repository AccountProject.root ArrivedChoice.id
        ArtifactPage.head BackgroundTask.id BackgroundTask.thread BranchCommit.sha
        BrokenAccount.account ContentMatch.path ConversationThread.address
        ConversationThread.environment ConversationThread.thread FileContents.path FileEntry.path
        FileShell.folder GitHubAccountHost.active GitHubAccountHost.default_account
        GitHubAccountHost.environment_variable GitHubAccountHost.host GitHubAccountHost.logins
        HandoffOption.environment_id HandoffOption.project_id HandoffProject.id
        HandoffProject.workspace_root HandoffRequest.environment HandoffRequest.id
        HandoffRequest.project HostProject.remote_url HostProject.root IssueComment.id IssueEvent.id
        IssueRef.host IssueRef.key IssueRef.project_id IssueRef.scope IssueRef.tracker
        IssueScope.host IssueScope.project_id IssueScope.scope IssueScope.tracker IssueThread.id
        IssueThread.project_id IssueTracker.host IssueTracker.tracker LimitSource.account
        LimitSource.id LimitSource.instance LimitsAccount.instance LineageRow.stop_subagent
        LineageRow.thread LinkedAgentHost.address LinkedAgentHost.id MediaSize.source MissingRoutines.agent
        ModelLabel.id ProjectScript.id ProjectScriptConfig.id PromptSuggestion.run
        ProviderInstall.operation ProviderLabel.driver ProviderLabel.instance ProviderStatus.driver
        ProviderStatus.instance ProviderUpdate.driver ProviderUpdate.instance
        PullRequestArtifact.commit PullRequestAt.project PullRequestAt.repository
        PullRequestKey.host PullRequestKey.repository PullRequestSummary.project
        RemoteOpenTarget.host RemoteOpenTarget.username Repository.branch Repository.cwd
        Repository.name Repository.repository_path ResetCreditOption.credit_id
        ResetCredits.next_credit_id SavedLimitSource.id SetupScript.terminal SignInMethod.id
        Signals.request Signals.run Signals.side_chat_of StackLayer.head_sha SubagentRow.key
        SubagentRow.place_environment SubagentRow.place_thread SubagentRow.stop SubagentRow.thread
        TakenOut.host TakenOut.thread TaskProject.id TaskProject.root TaskProject.switched_off
        ThreadComment.id TimelineEvent.id TimelineEvent.oid ToolApproval.instance
        ToolApproval.project_id ToolApproval.server ToolApproval.tool UnfinishedMove.arrived_as
        UnfinishedMove.environment UnfinishedMove.thread UsageAccessRequest.instance UsageWindow.id
        WebhookDelivery.id WorkflowRunSummary.run_id
    """,
    "an address to open, which the browser shows in its own spelling": """
        BranchPullRequest.url ExternalUsage.url IssueEvent.reference_url IssueLinkedPullRequest.url
        LocalServer.url PullRequestCheck.url PullRequestSummary.url ResolvedPullRequest.url
    """,
    "one of T3's own words, which the app translates": """
        BranchPullRequest.state FileShell.reveal IssueEvent.kind IssueLinkedPullRequest.state
        LinkedIssue.source LinkedPullRequest.source ProjectScript.icon ProjectScriptConfig.icon
        PullRequestAbilities.actions PullRequestAbilities.denied PullRequestAbilities.update_methods
        PullRequestAbilities.verdicts PullRequestAbilities.viewed_files PullRequestCheck.status
        PullRequestSummary.checks_state PullRequestSummary.review_decision PullRequestSummary.state
        Reaction.content RemoteOpenTarget.kind ResetCreditUse.outcome ResolvedPullRequest.state
        StackLayer.state TimelineEvent.kind TimelineEvent.state UsageWindow.kind
        WebhookSignature.encoding
    """,
    "a time or a color, which the app parses": """
        ArrivedChoice.created_at IssueComment.at IssueEvent.at LimitsAccount.accent_color
        PullRequestArtifact.html_updated PullRequestLabel.color PullRequestSummary.created
        PullRequestSummary.updated ThreadComment.at TimelineEvent.at UsageBucket.day
        UsageBucket.hour_start UsagePeriod.since_day UsagePeriod.since_time
        UsagePeriod.time_zone UsagePeriod.until_day UsagePeriod.until_time
    """,
    "editable Page content that the app reads and writes back to the same Block": """
        Embed.address Embed.name
    """,
    "what the person writes here": """
        FileContents.text IssueEdit.assignees IssueEdit.body IssueEdit.labels IssueEdit.title
        LineSetup.formula LineSetup.label PullRequestEdit.body PullRequestEdit.title
    """,
    "what the app compares and never shows": """
        ArrivedChoice.version FileAsset.mime_type LimitSource.endpoint LimitSource.models
        LimitSource.origin
        LimitsAccount.credential_fingerprint LimitsAccount.endpoint LimitsAccount.workspace_id
        Placement.active_order_key Placement.pin_order_key ThreadFailure.source
        UsageBucket.source_path
    """,
    "a command that Meta-Harness has written itself": """
        SetupOffer.install_command SetupOffer.sign_in_command
    """,
    "an action the person or the project's file wrote, which goes back unchanged": """
        ProjectScript.command ProjectScript.name ProjectScriptConfig.command
        ProjectScriptConfig.name ProjectScriptConfig.preview_url
    """,
    "shown as it is, as before the type was shared; spelling it out is a change of its own": """
        AppAction.description AppAction.name AppConnection.alias AppEntry.name
        AssignedRow.automation AssignedRow.title CapabilityFolder.name ChartPoint.label
        ContentMatch.text ContentSearch.regex_error ConversationThread.title HandoffOption.label
        HandoffOption.reason HandoffProject.title HostProject.title LinkedAgentHost.name LostValue.from
        LostValue.title LostValue.to MarkdownFile.path MarkdownFile.text Misfit.name Misfit.text
        OtherRow.title ProviderStatus.detail ProviderStatus.headline ProviderStatus.name
        ProviderStatus.version TakenOut.message TemplateEntry.icon TemplateEntry.title
        UnfinishedMove.label UnusedHome.holds
    """,
}


def shared_modules(settings: str) -> list[tuple[str, str]]:
    inputs = [tuple(path.split("::")) for path in INPUT.search(settings)[1].split(",")]
    return [(crate, module) for crate, module in inputs if crate != "crate"]


def exported_names(module: str, library: str) -> list[str]:
    body = re.search(rf"^pub mod {module} \{{(?:\}}|\n(.*?)^\}})", library, re.M | re.S)
    assert body, f"lib.rs has no module {module}"
    return re.findall(r"\b[A-Z]\w*", body[1] or "")


def shared_fields(names: list[str], source: str) -> dict[str, set[str]]:
    fields = {}
    for name in names:
        kinds = rf'^( *)pub (?:struct|enum) {name}(?: of "[^"]+")? \{{\n(.*?)^\1\}}'
        bodies = [body for _, body in re.findall(kinds, source, re.M | re.S)]
        assert len(bodies) == 1, f"{name} is written {len(bodies)} times in the core"
        bare = re.sub(r"^\s*#\[.*\]\n", "", bodies[0], flags=re.M)
        for line in PLACE.sub("", bare).splitlines():
            field = re.match(r"\s*(?:pub )?(\w+)\s*([:({])(.*)", line)
            if field:
                open_at_end = sum(map(line.count, "(<[")) - sum(map(line.count, ")>]"))
                assert not open_at_end, f"{name}: a type goes on after {line!r}"
                fields[f"{name}.{field[1]}"] = set(re.findall(r"[A-Za-z_]\w*", field[3]))
            else:
                assert re.fullmatch(r"\s*(#\[.*|\w+,|[)}],?|)", line), f"{name}: unread line {line!r}"
    return fields


def plain_fields(fields: dict[str, set[str]]) -> set[str]:
    return {field for field, words in fields.items() if "String" in words}


class SharedTypesTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.names, cls.fields = [], {}
        for crate, module in shared_modules(SETTINGS.read_text()):
            core = CORES[crate]
            names = exported_names(module, (core / "lib.rs").read_text())
            source = "\n".join(path.read_text() for path in sorted(core.rglob("*.rs")))
            cls.names += names
            cls.fields |= shared_fields(names, source)

    def test_the_cores_share_no_name_twice(self) -> None:
        self.assertEqual(sorted(self.names), sorted(set(self.names)))

    def test_every_core_the_app_reads_is_checked(self) -> None:
        settings = "rust_input: crate::api,meta-harness-core::data,liquid-core::more\n"
        self.assertEqual(
            shared_modules(settings), [("meta-harness-core", "data"), ("liquid-core", "more")]
        )
        self.assertEqual({crate for crate, _ in shared_modules(SETTINGS.read_text())}, set(CORES))

    def test_every_plain_text_the_app_gets_has_a_reason_not_to_be_shown_text(self) -> None:
        listed = [field for fields in PLAIN.values() for field in fields.split()]
        self.assertEqual(len(listed), len(set(listed)), "a field is listed twice")
        found = plain_fields(self.fields)
        self.assertEqual(
            sorted(found - set(listed)), [],
            "text from others takes ShownName, ShownText or ShownLines, or a reason in PLAIN",
        )
        self.assertEqual(sorted(set(listed) - found), [], "PLAIN lists fields that are gone")

    def test_shared_types_hold_only_shared_types_and_plain_values(self) -> None:
        known = SHARED | SHOWN | IDENTITIES | set(self.names)
        unknown = {
            field: sorted(words - known)
            for field, words in self.fields.items()
            if words - known
        }
        self.assertEqual(unknown, {})

    def test_text_in_fields_and_variants_is_found(self) -> None:
        source = """
pub struct Note {
    #[serde(default)]
    pub title: ShownName,
    pub tags: Option<Vec<String>>,
}
answers! {
    pub struct Track {
        pub key: String = "id" required,
        pub title: ShownName
            => |track| shown(&track["String"]),
        pub plays: u32 = "stats.plays",
    }
}
pub enum Step {
    Done,
    Said(String),
    Failed {
        reason: String,
    },
}
"""
        library = "pub mod data {\n    pub use crate::{Note, Step, Track};\n}\n"
        names = exported_names("data", library)
        found = plain_fields(shared_fields(names, source))
        self.assertEqual(found, {"Note.tags", "Step.Said", "Step.reason", "Track.key"})

    def test_a_type_over_several_lines_is_refused(self) -> None:
        for kind in ("Said(\n        String,\n    )", "pub said: Option<\n        String,\n    >"):
            with self.subTest(kind), self.assertRaisesRegex(AssertionError, "goes on after"):
                shared_fields(["Step"], f"pub enum Step {{\n    {kind},\n}}\n")


if __name__ == "__main__":
    unittest.main()

import java.io.PrintWriter;
import java.util.Set;
import org.junit.platform.launcher.TestExecutionListener;
import org.junit.platform.launcher.TestIdentifier;
import org.junit.platform.engine.TestExecutionResult;
import org.junit.platform.engine.support.descriptor.MethodSource;
import org.junit.platform.engine.discovery.DiscoverySelectors;
import org.junit.platform.launcher.core.LauncherDiscoveryRequestBuilder;
import org.junit.platform.launcher.core.LauncherFactory;
import org.junit.platform.launcher.listeners.SummaryGeneratingListener;

public final class PatchedSuite {
    public static void main(String[] args) {
        var request = LauncherDiscoveryRequestBuilder.request()
            .selectors(DiscoverySelectors.selectPackage("me.zed_0xff.zombie_buddy.test"))
            .build();
        var listener = new SummaryGeneratingListener();
        // Upstream deliberately aborts eight unfinished tests. Reject every new abort.
        var unexpected = new java.util.ArrayList<String>();
        var pending = Set.of("testMemberHandleResolvedAndCalled", "testNonOptionalMissingDropsPatch",
            "testVarHandleResolvedAndCalled", "testParamMemberHandleResolvedAndCalled",
            "testParamVarHandleResolvedAndCalled", "testTypeAliasCreatesRealInnerInstance",
            "testTypeAliasWithDifferentInput", "testConstructorDelegation");
        LauncherFactory.create().execute(request, listener, new TestExecutionListener() {
            public void executionFinished(TestIdentifier id, TestExecutionResult result) {
                if (result.getStatus() != TestExecutionResult.Status.ABORTED) return;
                if (id.getSource().orElse(null) instanceof MethodSource m && pending.contains(m.getMethodName()))
                    System.out.println("Upstream pending: " + id.getDisplayName());
                else unexpected.add(id.getUniqueId());
            }
        });
        var summary = listener.getSummary();
        var out = new PrintWriter(System.out, true);
        summary.printTo(out);
        summary.printFailuresTo(out);
        if (summary.getTestsFoundCount() < 48 || summary.getTestsSucceededCount() < 40 || summary.getTotalFailureCount() > 0
                || !unexpected.isEmpty() || summary.getTestsSkippedCount() > 0) System.exit(1);
    }
}

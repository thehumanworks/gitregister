// Installed by gitregister. Pi loads this extension for every project.
import { spawn } from "node:child_process";
import { once } from "node:events";
import { accessSync, constants, existsSync, statSync } from "node:fs";

const gitregister_bin = __GITREGISTER_PROGRAM__;

// Match the Git hooks' fallback when the original binary has moved.
function program() {
    try {
        if (gitregister_bin.startsWith("/") && statSync(gitregister_bin).isFile()) {
            accessSync(gitregister_bin, constants.X_OK);
            return gitregister_bin;
        }
    } catch {
        // Try PATH below.
    }
    return 'gitregister';
}

export default function (pi) {
    const report = (hook_event_name) => async (_, ctx) => {
        try {
            const session = ctx.sessionManager;
            const transcript_path = session.getSessionFile();
            // No file for --no-session. A new session has a name before the first prompt creates it.
            if (!transcript_path || !existsSync(transcript_path)) return;

            const cwd = session.getCwd();
            const input = JSON.stringify({
                hook_event_name, session_id: session.getSessionId(), transcript_path, cwd,
            });
            const child = spawn(program(), ["hook", "agent", "pi"], {
                cwd, stdio: ["pipe", "ignore", "ignore"], timeout: 3000, killSignal: "SIGKILL",
            });
            // The hook can exit without reading stdin, e.g. outside a Git repository.
            child.stdin.on("error", () => {});
            child.stdin.end(input);
            await once(child, "close");
        } catch {
            // A missing program or an unavailable directory must never interrupt Pi.
        }
    };

    pi.on("session_start", report("SessionStart"));
    pi.on("agent_end", report("Stop"));
    pi.on("session_shutdown", report("SessionEnd"));
}

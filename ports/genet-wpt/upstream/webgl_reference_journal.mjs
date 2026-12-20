import { appendFile } from "node:fs/promises";
import { setTimeout as pause } from "node:timers/promises";

const sharingErrors = new Set(["EBUSY", "EACCES", "EPERM"]);
const backoffMs = [25, 50, 100, 200, 400, 800];

export async function appendJournal(path, text) {
    for (let attempt = 0; ; ++attempt) {
        try {
            await appendFile(path, text);
            return;
        } catch (error) {
            if (process.platform !== "win32" || error.syscall !== "open"
                || !sharingErrors.has(error.code) || attempt >= backoffMs.length) {
                throw error;
            }
            await pause(backoffMs[attempt]);
        }
    }
}

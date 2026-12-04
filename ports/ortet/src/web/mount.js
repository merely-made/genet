// SPDX-License-Identifier: MPL-2.0

// Keep a mount alive while attached even if the embedder discards start()'s
// result. Observe every containing tree because mutations in a shadow tree
// do not reach an observer on the owner document.
export function observeCanvas(canvas, removed) {
    const owner = canvas.ownerDocument;
    let roots = [];
    let connected = canvas.isConnected;
    const observer = new MutationObserver(() => {
        if (canvas.ownerDocument !== owner || (connected && !canvas.isConnected)) {
            observer.disconnect();
            removed();
            return;
        }
        connected ||= canvas.isConnected;
        observeRoots();
    });
    function observeRoots() {
        const next = [owner];
        let root = canvas.getRootNode();
        while (root !== owner) {
            next.push(root);
            if (!root.host) break;
            root = root.host.getRootNode();
        }
        if (next.length === roots.length && next.every((r, i) => r === roots[i])) return;
        observer.disconnect();
        for (const node of next) observer.observe(node, { childList: true, subtree: true });
        roots = next;
    }
    observeRoots();
    return observer;
}

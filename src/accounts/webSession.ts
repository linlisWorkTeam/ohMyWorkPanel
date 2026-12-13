import { saveAuthUser } from "./authSession";

const key = "ohmyworkpanel_auth_token";

function storedToken() {
  try {
    return localStorage.getItem(key);
  } catch {
    return undefined;
  }
}

// A tab remains bound to its original identity until it signs in explicitly.
let token = storedToken() ?? null;
let persisted = token !== null;
const expired = new Set<() => void>();
const changes = new Set<() => void>();

export function getAuthToken() {
  return token;
}

export function onUnauthorized(listener: () => void) {
  expired.add(listener);
  return () => { expired.delete(listener); };
}

export function onTokenChange(listener: () => void) {
  changes.add(listener);
  return () => { changes.delete(listener); };
}

export function setAuthToken(next: string | null) {
  if (next === token) return;
  const previous = token;
  token = next;
  persisted = false;
  try {
    if (next) {
      localStorage.setItem(key, next);
      persisted = true;
    } else if (storedToken() === previous) {
      // A storage event from a newer login may still be in the browser's queue.
      localStorage.removeItem(key);
      saveAuthUser(null);
    }
  } catch {
    // Private browsing and quota failures still allow an in-memory session.
  }
  changes.forEach(listener => listener());
}

export function expireSession(expected: string | null) {
  if (!expected || token !== expected) return;
  setAuthToken(null);
  expired.forEach(listener => listener());
}

// Read current storage instead of trusting a potentially late event.
export function checkStoredSession() {
  if (!persisted) return;
  const latest = storedToken();
  if (latest !== undefined && latest !== token) expireSession(token);
}

if (typeof window !== "undefined") {
  window.addEventListener("storage", event => {
    if (event.key === key || event.key === null) checkStoredSession();
  });
  window.addEventListener("pageshow", checkStoredSession);
}

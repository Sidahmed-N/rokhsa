/**
 * The lock: one activation key per PC. Checked and enforced in Rust
 * (src-tauri/src/license); the screen only shows the PC's number, takes the
 * key and says what state the app is in.
 */

import { call } from "@/lib/tauri";

export interface LicenseStatus {
  /** Whether this build has a lock at all. */
  required: boolean;
  unlocked: boolean;
  /** This PC's number, which the school sends to get its key. */
  pcCode: string;
  /** Who the key was sold to; null on a PC unlocked by the old code. */
  school: string | null;
}

export const licenseStatus = () => call<LicenseStatus>("license_status");
export const activateApp = (key: string) => call<LicenseStatus>("activate_app", { key });

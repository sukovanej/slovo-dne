import type { DiagnosticCode } from "@solidjs/diagnostics";

/**
 * Codes Solid raises from wall-clock time, not from the code: a Loading fallback shown under
 * 150ms, an 8ms compute budget, requests that each "took real time", holds the user waited on.
 * The fake backend answers within a millisecond, so these fire only when the machine is busy.
 */
export const TIMING_CODES: DiagnosticCode[] = [
  "FALLBACK_FLASH",
  "HOT_SCOPE_TIME",
  "ASYNC_WATERFALL",
  "SILENT_HOLD",
  "LONG_HOLD",
];

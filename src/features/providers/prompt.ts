import type { PromptComposition } from "./model";

export const MAX_PROMPT_BYTES = 1_048_576;

/** What UTF-8 takes at most for one unit of a JavaScript string. */
const MAX_BYTES_PER_UNIT = 3;
const MAX_SEPARATOR_BYTES = 4;

const encoder = new TextEncoder();

export function promptByteLength(composition: PromptComposition): number {
  const beforeText = composition.beforeText.trim();
  const text = composition.text.trim();
  const afterText = composition.afterText.trim();
  const separatorBytes = afterText ? MAX_SEPARATOR_BYTES : 2;

  return (
    encoder.encode(beforeText).byteLength +
    encoder.encode(text).byteLength +
    encoder.encode(afterText).byteLength +
    separatorBytes
  );
}

/**
 * The prompt dock asks this with every key press, and measuring copies the whole
 * text. So only a prompt that is long enough to be too large is measured.
 */
export function isPromptTooLarge(composition: PromptComposition): boolean {
  const { beforeText, text, afterText } = composition;
  const units = beforeText.length + text.length + afterText.length;
  return (
    units * MAX_BYTES_PER_UNIT + MAX_SEPARATOR_BYTES > MAX_PROMPT_BYTES &&
    promptByteLength(composition) > MAX_PROMPT_BYTES
  );
}

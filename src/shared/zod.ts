// The form of Zod that leaves out what the app does not use. It has no texts for
// errors, so ask for the result only, or give a schema its own message. The full
// form would also build code from text, which Prompter's content policy forbids.
import * as z from "zod/mini";

export { z };

/** Text with more than white space in it, exactly as it was sent. */
export const NonBlankString = z.string().check(z.regex(/\S/));

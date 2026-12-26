// The form of Zod that leaves out what the app does not use. It has no texts for
// errors, so ask for the result only, or give a schema its own message.
import * as z from "zod/mini";

// Zod can turn a schema into code when it runs. Prompter's content policy
// forbids that, so without this setting every start would try it once and
// report a violation. It has to be set before the first schema exists.
z.config({ jitless: true });

export { z };

/** Text with more than white space in it, exactly as it was sent. */
export const NonBlankString = z.string().check(z.regex(/\S/));

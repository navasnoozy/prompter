import { useState } from "react";
import { Icon } from "../shared/Icon";

type StartProblemsProps = {
  problems: string[];
};

/**
 * What went wrong with the saved settings, until the user closes it. In the
 * status bar the next message would replace it, perhaps before anyone sees the
 * window: Prompter can start hidden, and a capture opens it.
 */
export function StartProblems({ problems }: StartProblemsProps) {
  const [isClosed, setIsClosed] = useState(false);
  if (isClosed || problems.length === 0) return null;

  return (
    <div className="start-problems" role="alert">
      <div>
        {problems.map((problem) => (
          <p key={problem}>{problem}</p>
        ))}
      </div>
      <button
        aria-label="Close message"
        className="icon-button"
        onClick={() => setIsClosed(true)}
        type="button"
      >
        <Icon name="close" />
      </button>
    </div>
  );
}

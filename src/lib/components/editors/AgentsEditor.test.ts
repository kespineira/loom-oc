import { afterEach, describe, expect, it, vi } from "vitest";
import { render, fireEvent, screen, within } from "@testing-library/svelte";
import AgentsEditor from "./AgentsEditor.svelte";
import { agentFiles } from "$lib/stores/agentFiles.svelte";
import type { AgentFile } from "$lib/tauri/commands";

function makeFile(overrides: Partial<AgentFile> = {}): AgentFile {
  return {
    path: "/tmp/project/.opencode/agent/review.md",
    name: "review",
    frontmatter: { description: "Reviews PRs", mode: "subagent" },
    body: "You are a reviewer.\n",
    raw: "---\ndescription: Reviews PRs\nmode: subagent\n---\nYou are a reviewer.\n",
    revision: "rev-1",
    mtime_ms: 0,
    format: "md",
    ...overrides,
  };
}

function makeJsonFile(overrides: Partial<AgentFile> = {}): AgentFile {
  const frontmatter = {
    description: "Reviews PRs (JSON)",
    mode: "subagent",
    prompt: "You are a JSON reviewer.",
  };
  return {
    path: "/tmp/project/.opencode/agent/review.json",
    name: "review",
    frontmatter,
    body: "",
    raw: `${JSON.stringify(frontmatter, null, 2)}\n`,
    revision: "rev-1",
    mtime_ms: 0,
    format: "json",
    ...overrides,
  };
}

/** Click on the agent row whose visible name matches `name`. We match by
 *  the dedicated `.agent__name` span so that <option> entries in the
 *  default-agent <select> don't trip the query. */
async function expandAgent(name: string) {
  const candidates = screen.getAllByText(name);
  const span = candidates.find((el) => el.classList.contains("agent__name"));
  if (!span) throw new Error(`agent row for "${name}" not found`);
  const header = span.closest("button");
  if (!header) throw new Error(`agent header for "${name}" not found`);
  await fireEvent.click(header);
}

describe("AgentsEditor (merged sources)", () => {
  afterEach(() => {
    agentFiles.clear();
  });

  it("renders agents from both opencode.json and agent files with origin badges", () => {
    const onChange = vi.fn();
    agentFiles.setLoaded([makeFile()]);

    render(AgentsEditor, {
      props: {
        config: { agent: { planner: { mode: "primary", description: "Plans" } } },
        onChange,
        fileScopeRoot: "/tmp/project",
        fileScopeKind: "project",
      },
    });

    // Both rows render. We assert via the dedicated agent name span so the
    // <option> entries in the default-agent <select> don't trigger
    // "multiple elements" matches.
    const planner = screen.getAllByText("planner").find((e) => e.classList.contains("agent__name"));
    const review = screen.getAllByText("review").find((e) => e.classList.contains("agent__name"));
    expect(planner).toBeInTheDocument();
    expect(review).toBeInTheDocument();
    expect(screen.getByText("in opencode.json")).toBeInTheDocument();
    expect(screen.getByText("review.md")).toBeInTheDocument();
  });

  it("flags conflicts when the same name exists in both sources", () => {
    const onChange = vi.fn();
    agentFiles.setLoaded([makeFile({ name: "shared", path: "/p/.opencode/agent/shared.md" })]);

    render(AgentsEditor, {
      props: {
        config: { agent: { shared: { mode: "primary" } } },
        onChange,
        fileScopeRoot: "/p",
        fileScopeKind: "project",
      },
    });

    const conflictBadges = screen.getAllByText("conflict");
    // Both rows should be flagged.
    expect(conflictBadges.length).toBe(2);
  });

  it("editing a file-origin agent stages a pending change instead of touching opencode.json", async () => {
    const onChange = vi.fn();
    const file = makeFile();
    agentFiles.setLoaded([file]);

    render(AgentsEditor, {
      props: {
        config: {},
        onChange,
        fileScopeRoot: "/tmp/project",
        fileScopeKind: "project",
      },
    });

    // Expand the row.
    await expandAgent("review");
    const description = screen.getByLabelText("Description") as HTMLInputElement;
    await fireEvent.input(description, { target: { value: "Reviews everything" } });

    expect(onChange).not.toHaveBeenCalled();
    const pending = agentFiles.pending.get(file.path);
    expect(pending).toBeDefined();
    expect(pending!.action).toBe("update");
    if (pending!.action !== "delete") {
      expect((pending!.frontmatter as Record<string, unknown>).description).toBe("Reviews everything");
    }
  });

  it("body edits on file-origin agents update the pending body, not config.agent.prompt", async () => {
    const onChange = vi.fn();
    const file = makeFile();
    agentFiles.setLoaded([file]);

    render(AgentsEditor, {
      props: {
        config: {},
        onChange,
        fileScopeRoot: "/tmp/project",
        fileScopeKind: "project",
      },
    });
    await expandAgent("review");

    const prompt = screen.getByLabelText("Prompt (file body)") as HTMLTextAreaElement;
    await fireEvent.input(prompt, { target: { value: "Strict reviewer." } });

    expect(onChange).not.toHaveBeenCalled();
    const pending = agentFiles.pending.get(file.path);
    expect(pending).toBeDefined();
    if (pending && pending.action !== "delete") {
      expect(pending.body).toBe("Strict reviewer.");
    }
  });

  it("removing a file-origin agent stages a delete change", async () => {
    const onChange = vi.fn();
    const file = makeFile();
    agentFiles.setLoaded([file]);

    render(AgentsEditor, {
      props: {
        config: {},
        onChange,
        fileScopeRoot: "/tmp/project",
        fileScopeKind: "project",
      },
    });
    await expandAgent("review");

    const removeButton = screen.getByRole("button", { name: /Delete file/i });
    await fireEvent.click(removeButton);

    const pending = agentFiles.pending.get(file.path);
    expect(pending?.action).toBe("delete");
    expect(onChange).not.toHaveBeenCalled();
  });

  it("editing a JSON-origin agent still flows through onChange", async () => {
    const onChange = vi.fn();

    render(AgentsEditor, {
      props: {
        config: { agent: { planner: { mode: "primary" } } },
        onChange,
        fileScopeRoot: "/tmp/project",
        fileScopeKind: "project",
      },
    });
    await expandAgent("planner");

    const description = screen.getByLabelText("Description") as HTMLInputElement;
    await fireEvent.input(description, { target: { value: "Plans things" } });

    expect(onChange).toHaveBeenCalled();
    const lastCall = onChange.mock.calls[onChange.mock.calls.length - 1]![0];
    expect(lastCall.agent.planner.description).toBe("Plans things");
  });

  it("Add agent dialog offers both destinations and stages a file create when chosen", async () => {
    const onChange = vi.fn();

    render(AgentsEditor, {
      props: {
        config: {},
        onChange,
        fileScopeRoot: "/tmp/project",
        fileScopeKind: "project",
      },
    });

    const nameInput = screen.getByPlaceholderText("Agent name") as HTMLInputElement;
    await fireEvent.input(nameInput, { target: { value: "newcomer" } });
    await fireEvent.click(screen.getByRole("button", { name: /Add agent/i }));

    // The dialog should be open with three options: inline JSON, new .md
    // file, and new .json file.
    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getByRole("button", { name: /Inside opencode\.json/i })).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: /newcomer\.md/i })).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: /newcomer\.json/i })).toBeInTheDocument();

    const mdButton = within(dialog).getByRole("button", { name: /newcomer\.md/i });
    await fireEvent.click(mdButton);

    const expectedPath = "/tmp/project/.opencode/agent/newcomer.md";
    const pending = agentFiles.pending.get(expectedPath);
    expect(pending?.action).toBe("create");
    if (pending && pending.action !== "delete") {
      expect(pending.format).toBe("md");
    }
    expect(onChange).not.toHaveBeenCalled();
  });

  describe("JSON-format agent files", () => {
    it("renders a JSON-origin agent with a json format badge and no body textarea", async () => {
      const onChange = vi.fn();
      agentFiles.setLoaded([makeJsonFile()]);

      render(AgentsEditor, {
        props: {
          config: {},
          onChange,
          fileScopeRoot: "/tmp/project",
          fileScopeKind: "project",
        },
      });
      await expandAgent("review");

      // Filename badge + format badge are both present.
      expect(screen.getByText("review.json")).toBeInTheDocument();
      expect(screen.getByText("json")).toBeInTheDocument();

      // No "Prompt (file body)" textarea — the prompt is a JSON field.
      expect(screen.queryByLabelText("Prompt (file body)")).toBeNull();
      // The plain "Prompt" field is shown instead, prefilled from
      // frontmatter.prompt.
      const prompt = screen.getByLabelText("Prompt") as HTMLTextAreaElement;
      expect(prompt.value).toBe("You are a JSON reviewer.");
    });

    it("editing prompt on a JSON-origin agent stages a frontmatter update, not a body change", async () => {
      const onChange = vi.fn();
      const file = makeJsonFile();
      agentFiles.setLoaded([file]);

      render(AgentsEditor, {
        props: {
          config: {},
          onChange,
          fileScopeRoot: "/tmp/project",
          fileScopeKind: "project",
        },
      });
      await expandAgent("review");

      const prompt = screen.getByLabelText("Prompt") as HTMLTextAreaElement;
      await fireEvent.input(prompt, { target: { value: "Stricter JSON reviewer." } });

      const pending = agentFiles.pending.get(file.path);
      expect(pending).toBeDefined();
      expect(pending?.action).toBe("update");
      if (pending && pending.action !== "delete") {
        expect(pending.format).toBe("json");
        // Body must stay empty for JSON files.
        expect(pending.body).toBe("");
        // The new prompt lives inside frontmatter.
        expect((pending.frontmatter as Record<string, unknown>).prompt).toBe("Stricter JSON reviewer.");
      }
      expect(onChange).not.toHaveBeenCalled();
    });

    it("editing description on a JSON-origin agent preserves format on the pending change", async () => {
      const onChange = vi.fn();
      const file = makeJsonFile();
      agentFiles.setLoaded([file]);

      render(AgentsEditor, {
        props: {
          config: {},
          onChange,
          fileScopeRoot: "/tmp/project",
          fileScopeKind: "project",
        },
      });
      await expandAgent("review");

      const description = screen.getByLabelText("Description") as HTMLInputElement;
      await fireEvent.input(description, { target: { value: "Reviews JSON things" } });

      const pending = agentFiles.pending.get(file.path);
      expect(pending).toBeDefined();
      if (pending && pending.action !== "delete") {
        expect(pending.format).toBe("json");
        expect((pending.frontmatter as Record<string, unknown>).description).toBe("Reviews JSON things");
      }
    });

    it("Add agent dialog can stage a JSON file create at .opencode/agent/<name>.json", async () => {
      const onChange = vi.fn();

      render(AgentsEditor, {
        props: {
          config: {},
          onChange,
          fileScopeRoot: "/tmp/project",
          fileScopeKind: "project",
        },
      });

      const nameInput = screen.getByPlaceholderText("Agent name") as HTMLInputElement;
      await fireEvent.input(nameInput, { target: { value: "jsonny" } });
      await fireEvent.click(screen.getByRole("button", { name: /Add agent/i }));

      const dialog = screen.getByRole("dialog");
      const jsonButton = within(dialog).getByRole("button", { name: /jsonny\.json/i });
      await fireEvent.click(jsonButton);

      const expectedPath = "/tmp/project/.opencode/agent/jsonny.json";
      const pending = agentFiles.pending.get(expectedPath);
      expect(pending?.action).toBe("create");
      if (pending && pending.action !== "delete") {
        expect(pending.format).toBe("json");
        expect(pending.body).toBe("");
      }
    });

    it("md and json variants of the same agent name both render and are flagged as conflicts", () => {
      const onChange = vi.fn();
      agentFiles.setLoaded([
        makeFile({ path: "/p/.opencode/agent/dup.md", name: "dup" }),
        makeJsonFile({ path: "/p/.opencode/agent/dup.json", name: "dup" }),
      ]);

      render(AgentsEditor, {
        props: { config: {}, onChange, fileScopeRoot: "/p", fileScopeKind: "project" },
      });

      // Both rows show up.
      expect(screen.getByText("dup.md")).toBeInTheDocument();
      expect(screen.getByText("dup.json")).toBeInTheDocument();
      // Both are flagged as conflicts.
      const conflictBadges = screen.getAllByText("conflict");
      expect(conflictBadges.length).toBe(2);
    });
  });
});

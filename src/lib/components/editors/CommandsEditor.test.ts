import { afterEach, describe, expect, it, vi } from "vitest";
import { render, fireEvent, screen, within } from "@testing-library/svelte";
import CommandsEditor from "./CommandsEditor.svelte";
import { commandFiles } from "$lib/stores/commandFiles.svelte";
import type { CommandFile } from "$lib/tauri/commands";

function makeFile(overrides: Partial<CommandFile> = {}): CommandFile {
  return {
    path: "/tmp/project/.opencode/command/build.md",
    name: "build",
    frontmatter: { description: "Run the build", agent: "build" },
    body: "Run pnpm build.\n",
    raw: "---\ndescription: Run the build\nagent: build\n---\nRun pnpm build.\n",
    revision: "rev-1",
    mtime_ms: 0,
    ...overrides,
  };
}

/** Click on the command row whose visible name is `/<name>`. We match by
 *  the dedicated `.command__name` span so unrelated text matches don't
 *  trip the query. */
async function expandCommand(name: string) {
  const candidates = screen.getAllByText(`/${name}`);
  const span = candidates.find((el) => el.classList.contains("command__name"));
  if (!span) throw new Error(`command row for "${name}" not found`);
  const header = span.closest("button");
  if (!header) throw new Error(`command header for "${name}" not found`);
  await fireEvent.click(header);
}

describe("CommandsEditor (merged sources)", () => {
  afterEach(() => {
    commandFiles.clear();
  });

  it("renders an empty state when neither JSON nor files have any commands", () => {
    const onChange = vi.fn();
    render(CommandsEditor, {
      props: {
        config: {},
        onChange,
        fileScopeRoot: "/tmp/project",
        fileScopeKind: "project",
      },
    });
    expect(screen.getByText("No commands configured.")).toBeInTheDocument();
  });

  it("renders commands from both opencode.json and command files with origin badges", () => {
    const onChange = vi.fn();
    commandFiles.setLoaded([makeFile()]);

    render(CommandsEditor, {
      props: {
        config: { command: { deploy: { template: "pnpm deploy" } } },
        onChange,
        fileScopeRoot: "/tmp/project",
        fileScopeKind: "project",
      },
    });

    const deploy = screen.getAllByText("/deploy").find((e) => e.classList.contains("command__name"));
    const build = screen.getAllByText("/build").find((e) => e.classList.contains("command__name"));
    expect(deploy).toBeInTheDocument();
    expect(build).toBeInTheDocument();
    expect(screen.getByText("in opencode.json")).toBeInTheDocument();
    expect(screen.getByText("build.md")).toBeInTheDocument();
  });

  it("flags conflicts when the same name exists in both sources", () => {
    const onChange = vi.fn();
    commandFiles.setLoaded([makeFile({ name: "shared", path: "/p/.opencode/command/shared.md" })]);

    render(CommandsEditor, {
      props: {
        config: { command: { shared: { template: "echo shared" } } },
        onChange,
        fileScopeRoot: "/p",
        fileScopeKind: "project",
      },
    });

    const conflictBadges = screen.getAllByText("conflict");
    expect(conflictBadges.length).toBe(2);
  });

  it("editing a file-origin command stages a pending change instead of touching opencode.json", async () => {
    const onChange = vi.fn();
    const file = makeFile();
    commandFiles.setLoaded([file]);

    render(CommandsEditor, {
      props: {
        config: {},
        onChange,
        fileScopeRoot: "/tmp/project",
        fileScopeKind: "project",
      },
    });

    await expandCommand("build");
    const description = screen.getByLabelText("Description") as HTMLInputElement;
    await fireEvent.input(description, { target: { value: "Run the production build" } });

    expect(onChange).not.toHaveBeenCalled();
    const pending = commandFiles.pending.get(file.path);
    expect(pending).toBeDefined();
    expect(pending!.action).toBe("update");
    if (pending!.action !== "delete") {
      expect((pending!.frontmatter as Record<string, unknown>).description).toBe("Run the production build");
    }
  });

  it("template edits on file-origin commands update the markdown body, not config.command.template", async () => {
    const onChange = vi.fn();
    const file = makeFile();
    commandFiles.setLoaded([file]);

    render(CommandsEditor, {
      props: {
        config: {},
        onChange,
        fileScopeRoot: "/tmp/project",
        fileScopeKind: "project",
      },
    });
    await expandCommand("build");

    const template = screen.getByLabelText("Template (file body)") as HTMLTextAreaElement;
    await fireEvent.input(template, { target: { value: "pnpm build --release" } });

    expect(onChange).not.toHaveBeenCalled();
    const pending = commandFiles.pending.get(file.path);
    expect(pending).toBeDefined();
    if (pending && pending.action !== "delete") {
      expect(pending.body).toBe("pnpm build --release");
      // Frontmatter must NOT carry a template key for file-origin commands.
      expect((pending.frontmatter as Record<string, unknown>).template).toBeUndefined();
    }
  });

  it("removing a file-origin command stages a delete change", async () => {
    const onChange = vi.fn();
    const file = makeFile();
    commandFiles.setLoaded([file]);

    render(CommandsEditor, {
      props: {
        config: {},
        onChange,
        fileScopeRoot: "/tmp/project",
        fileScopeKind: "project",
      },
    });
    await expandCommand("build");

    const removeButton = screen.getByRole("button", { name: /Delete file/i });
    await fireEvent.click(removeButton);

    const pending = commandFiles.pending.get(file.path);
    expect(pending?.action).toBe("delete");
    expect(onChange).not.toHaveBeenCalled();
  });

  it("editing a JSON-origin command still flows through onChange", async () => {
    const onChange = vi.fn();

    render(CommandsEditor, {
      props: {
        config: { command: { deploy: { template: "pnpm deploy" } } },
        onChange,
        fileScopeRoot: "/tmp/project",
        fileScopeKind: "project",
      },
    });
    await expandCommand("deploy");

    const description = screen.getByLabelText("Description") as HTMLInputElement;
    await fireEvent.input(description, { target: { value: "Ship to prod" } });

    expect(onChange).toHaveBeenCalled();
    const lastCall = onChange.mock.calls[onChange.mock.calls.length - 1]![0];
    expect(lastCall.command.deploy.description).toBe("Ship to prod");
    // Existing template must be preserved.
    expect(lastCall.command.deploy.template).toBe("pnpm deploy");
  });

  it("Add command dialog offers both destinations and stages a file create when chosen", async () => {
    const onChange = vi.fn();

    render(CommandsEditor, {
      props: {
        config: {},
        onChange,
        fileScopeRoot: "/tmp/project",
        fileScopeKind: "project",
      },
    });

    const nameInput = screen.getByPlaceholderText("Command name") as HTMLInputElement;
    await fireEvent.input(nameInput, { target: { value: "lint" } });
    const templateInput = screen.getByPlaceholderText("Command template") as HTMLTextAreaElement;
    await fireEvent.input(templateInput, { target: { value: "pnpm lint" } });
    await fireEvent.click(screen.getByRole("button", { name: /Add command/i }));

    const dialog = screen.getByRole("dialog");
    const fileButton = within(dialog).getByRole("button", { name: /\.opencode\/command\/lint\.md/i });
    await fireEvent.click(fileButton);

    const expectedPath = "/tmp/project/.opencode/command/lint.md";
    const pending = commandFiles.pending.get(expectedPath);
    expect(pending?.action).toBe("create");
    if (pending && pending.action !== "delete") {
      expect(pending.body).toBe("pnpm lint");
    }
    expect(onChange).not.toHaveBeenCalled();
  });
});

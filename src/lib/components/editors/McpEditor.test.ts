import { describe, expect, it, vi } from "vitest";
import { render, fireEvent, screen } from "@testing-library/svelte";
import McpEditor from "./McpEditor.svelte";

describe("McpEditor", () => {
  it("renders no server rows when config.mcp is empty", () => {
    const onChange = vi.fn();
    render(McpEditor, { props: { config: {}, onChange } });

    expect(screen.getByPlaceholderText("Server name (e.g. filesystem)")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Add server/i })).toBeInTheDocument();
    expect(onChange).not.toHaveBeenCalled();
  });

  it("renders existing servers from config", () => {
    const onChange = vi.fn();
    const config = {
      mcp: {
        filesystem: { type: "local" as const, command: ["npx", "fs"], enabled: true },
      },
    };
    render(McpEditor, { props: { config, onChange } });

    expect(screen.getByText("filesystem")).toBeInTheDocument();
    expect(screen.getByText("local")).toBeInTheDocument();
  });

  it("adds a remote server via the form", async () => {
    const onChange = vi.fn();
    render(McpEditor, { props: { config: {}, onChange } });

    const nameInput = screen.getByPlaceholderText("Server name (e.g. filesystem)") as HTMLInputElement;
    const urlInput = screen.getByPlaceholderText("https://mcp.example.com/mcp") as HTMLInputElement;

    await fireEvent.input(nameInput, { target: { value: "search" } });
    await fireEvent.input(urlInput, { target: { value: "https://mcp.example.com/mcp" } });

    await fireEvent.click(screen.getByRole("button", { name: /Add server/i }));

    expect(onChange).toHaveBeenCalledTimes(1);
    const payload = onChange.mock.calls[0]![0];
    expect(payload.mcp).toBeDefined();
    expect(payload.mcp.search).toEqual({
      type: "remote",
      url: "https://mcp.example.com/mcp",
      enabled: true,
    });
  });

  it("removes a server when its remove button is clicked", async () => {
    const onChange = vi.fn();
    const config = {
      mcp: {
        filesystem: { type: "local" as const, command: ["npx", "fs"], enabled: true },
        search: { type: "remote" as const, url: "https://mcp.example.com/mcp", enabled: true },
      },
    };
    render(McpEditor, { props: { config, onChange } });

    // expand "filesystem"
    await fireEvent.click(screen.getByText("filesystem"));

    const removeButton = screen.getByRole("button", { name: /Remove server/i });
    await fireEvent.click(removeButton);

    expect(onChange).toHaveBeenCalledTimes(1);
    const payload = onChange.mock.calls[0]![0];
    expect(payload.mcp).toBeDefined();
    expect(payload.mcp.filesystem).toBeUndefined();
    expect(payload.mcp.search).toBeDefined();
  });

  it("preserves other top-level config fields when adding a server", async () => {
    const onChange = vi.fn();
    const config = { shell: "/bin/zsh" };
    render(McpEditor, { props: { config, onChange } });

    const nameInput = screen.getByPlaceholderText("Server name (e.g. filesystem)") as HTMLInputElement;
    const urlInput = screen.getByPlaceholderText("https://mcp.example.com/mcp") as HTMLInputElement;
    await fireEvent.input(nameInput, { target: { value: "search" } });
    await fireEvent.input(urlInput, { target: { value: "https://mcp.example.com/mcp" } });

    await fireEvent.click(screen.getByRole("button", { name: /Add server/i }));

    expect(onChange).toHaveBeenCalledWith(
      expect.objectContaining({
        shell: "/bin/zsh",
        mcp: expect.objectContaining({ search: expect.any(Object) }),
      }),
    );
  });
});

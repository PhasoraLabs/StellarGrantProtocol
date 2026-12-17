import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { logger } from "../../src/config/logger";
import { EmailPayload, EmailService } from "../../src/services/email-service";
import { NotificationQueue } from "../../src/services/notification-queue";

const payload = (to: string, event: EmailPayload["event"] = "grant_created"): EmailPayload => ({
  to,
  event,
  data: {},
});

const flush = (queue: NotificationQueue): Promise<void> => (queue as any).flush();

function setup(send: (payload: EmailPayload) => Promise<void> = async () => undefined) {
  const mock = vi.fn(send);
  return {
    send: mock,
    queue: new NotificationQueue({ send: mock } as unknown as EmailService),
  };
}

describe("NotificationQueue (#1579)", () => {
  beforeEach(() => {
    vi.spyOn(logger, "warn").mockImplementation(() => logger);
  });

  afterEach(() => {
    vi.restoreAllMocks();
    vi.useRealTimers();
  });

  it("enqueues jobs in order and drains them in batches of ten", async () => {
    const { send, queue } = setup();
    const jobs = Array.from({ length: 12 }, (_, index) => payload(`user${index}@example.com`));
    jobs.forEach((job) => queue.enqueue(job));

    await flush(queue);

    expect(send).toHaveBeenCalledTimes(10);
    expect(send.mock.calls.map(([job]) => job)).toEqual(jobs.slice(0, 10));

    await flush(queue);

    expect(send).toHaveBeenCalledTimes(12);
    expect(send.mock.calls.map(([job]) => job)).toEqual(jobs);
  });

  it("retries a failed job after later jobs and drops it after three attempts", async () => {
    const failing = payload("failing@example.com", "milestone_submitted");
    const succeeding = payload("ok@example.com", "grant_funded");
    const { send, queue } = setup(async (job) => {
      if (job === failing) throw new Error("send failed");
    });
    queue.enqueue(failing);
    queue.enqueue(succeeding);

    await flush(queue);
    await flush(queue);
    await flush(queue);

    expect(send).toHaveBeenCalledTimes(4);
    expect(send.mock.calls.map(([job]) => job)).toEqual([
      failing,
      succeeding,
      failing,
      failing,
    ]);
    expect(logger.warn).toHaveBeenCalledWith("Dropping notification after max retries", {
      event: failing.event,
      to: failing.to,
    });

    await flush(queue);
    expect(send).toHaveBeenCalledTimes(4);
  });

  it("clears a transient failure after a later retry", async () => {
    const flaky = payload("flaky@example.com");
    let attempts = 0;
    const { send, queue } = setup(async (job) => {
      if (job === flaky && attempts++ === 0) throw new Error("temporary failure");
    });
    queue.enqueue(flaky);

    await flush(queue);
    await flush(queue);

    expect(send).toHaveBeenCalledTimes(2);
    expect(logger.warn).not.toHaveBeenCalled();
  });

  it("does not process the same batch twice when flushes overlap", async () => {
    let release!: () => void;
    const firstSend = new Promise<void>((resolve) => {
      release = resolve;
    });
    const { send, queue } = setup(async () => firstSend);
    queue.enqueue(payload("first@example.com"));
    queue.enqueue(payload("second@example.com"));

    const firstFlush = flush(queue);
    await flush(queue);
    expect(send).toHaveBeenCalledTimes(1);

    release();
    await firstFlush;

    await flush(queue);
    expect(send).toHaveBeenCalledTimes(2);
  });

  it("stops scheduled flushing on shutdown and drains pending jobs on a final flush", async () => {
    vi.useFakeTimers();
    const { send, queue } = setup();
    queue.enqueue(payload("first@example.com"));
    queue.start(1000);
    queue.start(1000);

    expect(vi.getTimerCount()).toBe(1);
    await vi.advanceTimersByTimeAsync(1000);
    expect(send).toHaveBeenCalledTimes(1);

    queue.enqueue(payload("second@example.com"));
    queue.stop();

    expect(vi.getTimerCount()).toBe(0);
    await vi.advanceTimersByTimeAsync(5000);
    expect(send).toHaveBeenCalledTimes(1);

    await flush(queue);
    expect(send).toHaveBeenCalledTimes(2);
  });
});

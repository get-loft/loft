import { api } from "../lib/api";
import { useLiveRead } from "./useCiQueue";

const load = () => api.heavyJobs();

/** This Mac's heavy jobs, live. */
export function useHeavyJobs() {
  const { value: jobs, ...read } = useLiveRead("heavy_jobs", load);
  return { jobs, ...read };
}

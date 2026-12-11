import { get, put } from './client';
export type Settings = {
  host: string;
  port: number;
  upstream_timeout_seconds: number;
  first_token_timeout_seconds: number;
  request_retry_attempts: number;
  first_token_timeout_priority_penalty: number;
  upstream_timeout_priority_penalty: number;
  request_failure_priority_penalty: number;
  low_cache_priority_enabled: boolean;
  low_cache_consecutive: number;
  low_cache_threshold_percent: number;
  low_cache_min_input_tokens: number;
  low_cache_priority_penalty: number;
  slow_first_token_enabled: boolean;
  slow_first_token_consecutive: number;
  slow_first_token_threshold_seconds: number;
  slow_first_token_priority_penalty: number;
  throughput_average_enabled: boolean;
  throughput_average_window: number;
  throughput_average_threshold: number;
  throughput_average_priority_penalty: number;
  upstream_proxy_enabled: boolean;
  upstream_proxy_url: string;
  monitoring_enabled: boolean;
  monitoring_interval_minutes: number;
  monitoring_recent_count: number;
  monitoring_start_time: string | null;
  monitoring_end_time: string | null;
  monitoring_weekdays: number[];
  local_token: string;
  launch_at_login: boolean;
};
export type MonitoringSettings = {
  monitoring_enabled: boolean;
  monitoring_start_time: string | null;
  monitoring_end_time: string | null;
  monitoring_weekdays: number[];
  monitoring_interval_minutes: number;
  monitoring_recent_count: number;
};
export const settingsApi = {
  get: () => get<Settings>('/api/settings'),
  update: (v: Settings) => put<Settings>('/api/settings', v),
  updateMonitoring: (v: MonitoringSettings) =>
    put<MonitoringSettings>('/api/settings/monitoring', v),
};

import { get } from './client';
export type MonitorRecord = {
  checked_at: string;
  model?: string;
  success: boolean;
  duration_ms?: number;
  status_code?: number;
  error_message?: string;
  error_code?: string;
};
export type MonitorItem = {
  account_id: string;
  account_name: string;
  account_type: string;
  provider: string | null;
  super_priority: boolean;
  account_status: string;
  multiplier: number;
  priority: number;
  monitor_average_duration_ms?: number;
  recent_200_avg_first_token_ms?: number | null;
  recent_200_avg_throughput?: number | null;
  recent_200_request_count?: number;
  records: MonitorRecord[];
  model?: string;
};
export const monitorApi = {
  list: () =>
    get<{
      items: MonitorItem[];
      monitoring_enabled: boolean;
      monitoring_start_time: string | null;
      monitoring_end_time: string | null;
      monitoring_weekdays: number[];
      monitoring_interval_minutes: number;
      monitoring_recent_count: number;
    }>('/api/monitor/records'),
};

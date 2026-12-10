<template>
  <el-switch
    :model-value="enabled"
    :disabled="!provider || busy"
    :loading="savingId === accountId"
    :aria-label="`${accountName} 超级优先`"
    @change="(value: string | number | boolean) => change(Boolean(value))"
  />
  <el-tag v-if="enabled && (priority <= 3 || status !== 'active')" type="info" size="small">
    暂未生效
  </el-tag>
</template>

<script lang="ts">
import { ref } from 'vue';

// Serialize changes and refresh across every instance of this shared control.
const busy = ref(false);
const savingId = ref<string>();
</script>

<script setup lang="ts">
import { ElMessage } from 'element-plus';
import { accountsApi } from '../../api/accounts';

const props = defineProps<{
  accountId: string;
  accountName: string;
  provider?: string | null;
  enabled: boolean;
  priority: number;
  status: string;
  refresh: () => Promise<void>;
}>();

const change = async (enabled: boolean) => {
  if (busy.value || !props.provider) return;
  const accountId = props.accountId;
  busy.value = true;
  savingId.value = accountId;
  try {
    await accountsApi.setSuperPriority(accountId, enabled);
    await props.refresh();
    ElMessage.success(enabled ? '超级优先已开启' : '超级优先已关闭');
  } catch (error) {
    ElMessage.error(String(error));
  } finally {
    savingId.value = undefined;
    busy.value = false;
  }
};
</script>
